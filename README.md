# Mimic

Voice changer for Discord and games (Windows, Tauri + React).

Run: `npm install`, then `npm run tauri dev`.
In Discord or a game, pick **CABLE Output** as the microphone (needs VB-CABLE).

Tests: `npm test` and `cargo test --manifest-path src-tauri/Cargo.toml`.
Type to talk needs a Qwen TTS voice studio; set `studio_url` in the settings file (default `http://127.0.0.1:7865`).

## Mic clean-up, shortcuts and editing

- **Mic clean-up** (Voice page): low cut, gate, EQ, compressor and limiter, ported from [Spud](https://github.com/emrisca/spud).
- Don't send the same mic to CABLE Input from Spud and Mimic at once; the two copies arrive out of step and sound distorted.
- Any single key can be a shortcut. While Mimic is open, that key is taken from other programs.
- **Edit** on a soundboard clip cuts parts out. The first version is kept, so **Restore original** works.

## Look

The `main` theme is Venom Ink: black and white pixel art. The background, the head and the app icon are made from third-party fan art of Venom (a Marvel character); the artist's signature is kept. That artwork is not mine to license and will be removed on request.
