//! Makes one short line with the real studio. Nothing is played.
#[tokio::main]
async fn main() {
    let url = mimic_lib::settings::Settings::default().studio_url;
    let health = mimic_lib::studio::health(&url).await.expect("health");
    println!("voices: {} preset, {} of your own", health["voices"].as_array().map_or(0, Vec::len), health["my_voices"].as_array().map_or(0, Vec::len));
    match mimic_lib::studio::speak(&url, "ryan", "Mimic is connected.", "English", "").await {
        Ok(wav) => println!("spoke: {} seconds", mimic_lib::clips::decode(&wav).unwrap().len() as f32 / 48_000.0),
        Err(e) => println!("failed: {e}"),
    }
}
