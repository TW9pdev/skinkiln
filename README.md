<img src="assets/logo.png" width="128" alt="Skinkiln logo: a torn photo with a blocky skin behind it">

# Skinkiln

Skinkiln turns a photo into a 64×64 skin for Minecraft, on your own PC. You drop a photo, wait 7 to 10 seconds (on an RTX 4060), look at the skin in 3D, try again if you like, compare your last four skins and save the best one as a PNG. There is no account, and the photo is never uploaded or written to disk.

![The Skinkiln window: an 1870s photo of an actor in samurai armor on the left, the finished skin on the right](docs/samurai.png)

| A painting | A dog |
|---|---|
| ![Manet's painting The Fifer and its skin in the Skinkiln window](docs/fifer.png) | ![A golden retriever and its skin in the Skinkiln window](docs/dog.png) |

These are real results from the app. The samurai window shows four tries; for the dog, the best of three is shown. Pictures: Suzuki Shin'ichi I, 1870s, The Met (CC0); Édouard Manet, 1866 (public domain); Apurv013 (CC0).

**NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.**

Skinkiln is published by [TW9pdev](https://github.com/TW9pdev), who is responsible for it; Mojang and Microsoft are not. Contact: [skinkiln.hypertext461@passmail.net](mailto:skinkiln.hypertext461@passmail.net). For bugs, you can also [open an issue](https://github.com/TW9pdev/skinkiln/issues).

## Install

You need Windows 10 or 11 (64-bit), 3 GB of disk space, and a graphics card with Vulkan and about 5 GB of free video memory. Only an RTX 4060 8 GB has been tested.

Windows also needs two free parts from Microsoft, which most PCs already have: [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/) and the [Visual C++ runtime](https://aka.ms/vs/17/release/vc_redist.x64.exe). Skinkiln tells you if one is missing.

1. Download the zip from the [latest release](https://github.com/TW9pdev/skinkiln/releases/latest) and extract all of it.
2. Double-click `setup.cmd`, once. It downloads the engine and the models (2.8 GB) from their authors and checks every file.
3. Open `skinkiln.exe`.

The app is not signed, so Windows may show a warning the first time. If you prefer, [build it yourself](#build-from-source). To remove Skinkiln, delete its folder, and `skinkiln-webview` in your `%TEMP%` folder.

The first skin can take about a minute while the graphics driver prepares itself.

## Put the skin in the game

- **Java Edition:** in the Minecraft Launcher, open Skins, then New skin. Choose the Classic (wide arms) model and pick your PNG.
- **Bedrock Edition on Windows or mobile:** in the Dressing Room, open the Classic Skins tab, then Owned and Import. Pick your PNG and choose the model with normal (wide) arms.

## Limits

- Clothes that are not in the photo are invented. A full-body picture gives the best result.
- A few stray grey pixels can remain. "Try again" makes another version, and your last four skins stay next to the preview until you close the app.
- If a game is using the graphics card, a skin can take a minute instead of a few seconds.
- iPhone HEIC photos may have to be converted to JPEG first.
- Only use photos you have the right to use, and ask people before turning them into a skin.

## How it works

The app is a small Rust window around a local page. It starts `sd-server` from [stable-diffusion.cpp](https://github.com/leejet/stable-diffusion.cpp), which runs FLUX.2 [klein] base 4B with the [Sking](https://huggingface.co/EntropyDrop/Sking) v73 LoRA. The model draws a 768×768 sheet with the unfolded skin in one corner, and `src/skin.rs` reads the 64×64 texels from it.

Three things make it fast:

- Three sampling steps. On the pictures tested, going up to ten changed the skin less than using another seed.
- The model stays on the graphics card between skins (about 3 GB). It is unloaded after 2 minutes without use.
- Sking always uses an empty prompt, so its encoding is stored in `models/empty-prompt.npy` and the 2.5 GB text encoder is not needed.

## Build from source

You need [Git](https://git-scm.com), [Rust](https://rustup.rs) and the C++ build tools of Visual Studio, which the Rust installer offers to add.

```powershell
git clone https://github.com/TW9pdev/skinkiln
cd skinkiln
.\setup.cmd
cargo build --release
copy target\release\skinkiln.exe .
.\skinkiln.exe
```

`skinkiln.exe --serve 8099` runs the app without a window, at http://127.0.0.1:8099. `cargo test` tests the app, and `node tests/page.mjs` tests its page in Edge, without a graphics card. `node scripts/package.mjs` makes the zip.

## Licence and credits

Skinkiln is under the [GNU AGPL-3.0](LICENSE). The skin extraction is derived from EntropyDrop's AGPL-3.0 code, and the Sking model it uses has the same licence. If you share a modified version, or let people use one over a network, you must offer its source code under the same licence.

| Part | Author | Licence |
|---|---|---|
| Sking v73 LoRA and extraction method | [EntropyDrop](https://github.com/EntropyDrop) | AGPL-3.0 |
| FLUX.2 [klein] base 4B and VAE | [Black Forest Labs](https://huggingface.co/black-forest-labs/FLUX.2-klein-base-4B) | Apache-2.0 |
| stable-diffusion.cpp | [leejet](https://github.com/leejet/stable-diffusion.cpp) | MIT |
| Encoding of the empty prompt | made with [Qwen3-4B](https://huggingface.co/Qwen/Qwen3-4B) | Apache-2.0 |

Details are in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

Minecraft is a trademark of Microsoft. No Minecraft code, texture, font, sound or logo is included in this repository. FLUX is a trademark of Black Forest Labs, which has no link with this project.
