use crate::audio::resample::to_mono_48k;
use std::path::Path;

/// Any WAV, as mono 48 kHz.
pub fn decode(bytes: &[u8]) -> Result<Vec<f32>, String> {
    let bad = |e: hound::Error| format!("Not a WAV file: {e}");
    let mut reader = hound::WavReader::new(std::io::Cursor::new(bytes)).map_err(bad)?;
    let spec = reader.spec();
    let samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().collect::<Result<_, _>>().map_err(bad)?,
        hound::SampleFormat::Int => {
            let scale = (1u32 << (spec.bits_per_sample - 1)) as f32;
            reader.samples::<i32>().map(|s| s.map(|v| v as f32 / scale)).collect::<Result<_, _>>().map_err(bad)?
        }
    };
    Ok(to_mono_48k(&samples, spec.channels as usize, spec.sample_rate))
}

/// Mono 48 kHz samples as a 16-bit WAV.
pub fn encode(audio: &[f32]) -> Result<Vec<u8>, String> {
    let spec = hound::WavSpec { channels: 1, sample_rate: crate::engine::RATE, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut out = std::io::Cursor::new(Vec::new());
    let mut writer = hound::WavWriter::new(&mut out, spec).map_err(|e| e.to_string())?;
    for v in audio {
        writer.write_sample((v.clamp(-1.0, 1.0) * i16::MAX as f32) as i16).map_err(|e| e.to_string())?;
    }
    writer.finalize().map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// `audio` without the given (from, to) stretches, in seconds.
pub fn cut(audio: &[f32], cuts: &[(f32, f32)]) -> Vec<f32> {
    let at = |seconds: f32| ((seconds.max(0.0) * crate::engine::RATE as f32) as usize).min(audio.len());
    let mut ranges: Vec<(usize, usize)> = cuts.iter().map(|&(a, b)| (at(a), at(b))).filter(|(a, b)| a < b).collect();
    ranges.sort();
    let mut out = Vec::new();
    let mut kept_from = 0;
    for (from, to) in ranges {
        if from > kept_from {
            out.extend_from_slice(&audio[kept_from..from]);
        }
        kept_from = kept_from.max(to);
    }
    out.extend_from_slice(&audio[kept_from..]);
    out
}

fn original(dir: &Path, id: &str) -> std::path::PathBuf {
    dir.join(format!("{id}.orig.wav"))
}

/// Cut a stored clip, keeping the first version so it can be restored.
pub fn edit(dir: &Path, id: &str, cuts: &[(f32, f32)]) -> Result<(), String> {
    let file = dir.join(format!("{id}.wav"));
    let audio = cut(&decode(&std::fs::read(&file).map_err(|e| e.to_string())?)?, cuts);
    if audio.is_empty() {
        return Err("That would cut out everything".into());
    }
    if !original(dir, id).exists() {
        std::fs::copy(&file, original(dir, id)).map_err(|e| e.to_string())?;
    }
    std::fs::write(&file, encode(&audio)?).map_err(|e| e.to_string())
}

pub fn restore(dir: &Path, id: &str) -> Result<(), String> {
    if !original(dir, id).exists() {
        return Err("This clip has not been edited".into());
    }
    std::fs::rename(original(dir, id), dir.join(format!("{id}.wav"))).map_err(|e| e.to_string())
}

/// Keep a copy of `bytes` in `dir`, returning its id.
pub fn store(dir: &Path, bytes: &[u8]) -> Result<String, String> {
    decode(bytes)?;
    let id = format!("{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?.as_nanos());
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(format!("{id}.wav")), bytes).map_err(|e| e.to_string())?;
    Ok(id)
}

/// Copy a sound file in. Returns (id, name).
pub fn add(dir: &Path, source: &Path) -> Result<(String, String), String> {
    let file = source.file_name().and_then(|n| n.to_str()).unwrap_or("that file");
    let id = std::fs::read(source).map_err(|e| e.to_string())
        .and_then(|bytes| store(dir, &bytes))
        .map_err(|e| format!("{file}: {e}"))?;
    let name = source.file_stem().and_then(|n| n.to_str()).unwrap_or("Clip").to_string();
    Ok((id, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(rate: u32, channels: u16, frames: u32) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        let spec = hound::WavSpec { channels, sample_rate: rate, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut w = hound::WavWriter::new(&mut out, spec).unwrap();
        for _ in 0..frames * channels as u32 { w.write_sample(16384i16).unwrap(); }
        w.finalize().unwrap();
        out.into_inner()
    }
    #[test]
    fn a_studio_wav_is_turned_into_mono_48k() {
        let audio = decode(&wav(24_000, 2, 24_000)).unwrap();
        assert!((audio.len() as i64 - 48_000).abs() <= 2, "{}", audio.len());
        assert!((audio[100] - 0.5).abs() < 0.001);
    }
    #[test]
    fn a_file_that_is_not_a_wav_is_named_in_the_error() {
        let dir = std::env::temp_dir().join(format!("mimic-clips-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("song.mp3"), "not audio").unwrap();
        let error = add(&dir.join("clips"), &dir.join("song.mp3")).unwrap_err();
        assert!(error.contains("song.mp3"), "{error}");
    }
    #[test]
    fn an_added_file_is_copied_in() {
        let dir = std::env::temp_dir().join(format!("mimic-clips2-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Air horn.wav"), wav(48_000, 1, 10)).unwrap();
        let (id, name) = add(&dir.join("clips"), &dir.join("Air horn.wav")).unwrap();
        assert_eq!(name, "Air horn");
        assert!(dir.join("clips").join(format!("{id}.wav")).exists());
    }
    #[test]
    fn a_recording_survives_being_saved() {
        let audio = vec![0.0, 0.5, -0.5, 2.0];
        let back = decode(&encode(&audio).unwrap()).unwrap();
        assert_eq!(back.len(), 4);
        assert!((back[1] - 0.5).abs() < 0.001 && (back[2] + 0.5).abs() < 0.001 && back[3] > 0.99);
    }
    #[test]
    fn cut_parts_are_removed_and_the_rest_joined() {
        let audio: Vec<f32> = (0..48_000 * 4).map(|i| (i / 48_000) as f32 / 10.0).collect();
        let out = cut(&audio, &[(3.0, 9.0), (1.0, 2.0)]);
        assert_eq!(out.len(), 48_000 * 2);
        assert_eq!((out[100], out[48_000 + 100]), (0.0, 0.2));
    }
    #[test]
    fn the_original_can_be_brought_back_after_editing() {
        let dir = std::env::temp_dir().join(format!("mimic-edit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let id = store(&dir, &wav(48_000, 1, 48_000)).unwrap();
        let length = |id: &str| decode(&std::fs::read(dir.join(format!("{id}.wav"))).unwrap()).unwrap().len();
        edit(&dir, &id, &[(0.0, 0.5)]).unwrap();
        edit(&dir, &id, &[(0.0, 0.25)]).unwrap();
        assert_eq!(length(&id), 12_000);
        restore(&dir, &id).unwrap();
        assert_eq!(length(&id), 48_000);
        assert!(edit(&dir, &id, &[(0.0, 9.0)]).is_err(), "cutting everything is refused");
    }
}
