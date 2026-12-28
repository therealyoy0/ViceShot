# ViceShot

A free camera, speed blur, spinning wheels, a light for your car alone and film looks, right inside GTA VI's own photo studio.

ViceShot turns the game's photo studio into a full one. There is no extra menu to open: everything sits in the studio's own menu, in clearer tabs.

## What it adds

- **Free Camera**: leaves the character behind and flies anywhere, at the speed of the studio's own Camera Speed setting
- **Speed Blur**: the scenery streaks past your vehicle, by how fast it really goes. The car stays sharp, and what its paint and windows mirror streaks too
- **Wheel Spin**: the wheels of the last vehicle you drove look like they are turning, tyres included
- **Subject Light**: brightens or darkens the last vehicle you drove, and nothing else
- 7 moods (Teal and Orange, Golden Hour, Neon, Noir...), clarity, vibrance, faded blacks, film halation
- Black and white with colored filters, split toning, light leaks, camcorder look
- Creative blur (miniature or edges) with round, hexagon, octagon, star or heart lights
- Anamorphic flares and cinema bars (1.85 to 2.76)
- Pick how photos are saved: PNG, JPEG, or HDR (JPEG XR, only with an HDR screen)

In English and French, following the game's language.

## Requirements

- [Vodka Continued](https://git.gtahub.st/ClemEsBot1/vodka-continued) **1.1.3**, no other version
- Its normal renderer. With the native renderer, ViceShot does nothing

## Install

1. Close the game and the launcher.
2. In the folder of Vodka Continued, rename `vodka-continued.exe` to `vodka-continued.exe.original`. Do not delete it.
3. Copy the `vodka-continued.exe` of the ViceShot zip there.
4. Start the game as usual. The shaders you have already prepared stay valid.

Photos go to the `screenshots` folder of Vodka Continued's data.

**To remove it:** delete ViceShot's `vodka-continued.exe` and give the original its name back. An update of Vodka Continued removes ViceShot too.

## Free Camera

Turn it on in the **Framing** tab. It is off each time you open the studio, and the game's own camera comes back when you turn it off.

| Xbox controller | What it does |
| --- | --- |
| Left stick | Forward, back and to the sides |
| Right stick | Looks around |
| RT / LT | Up / down |
| Y | Hides the studio's interface, and brings it back |
| D-pad up / down, interface hidden | Zooms in / out |
| D-pad left / right, interface hidden | Tilts |
| Click the left stick | Back to where the camera started |

While you move one of the studio's lights, the camera stays where it is. It goes through walls, and far from your character the world can be less detailed.

## Why an exe, and not a mod?

Because a mod cannot do all of this today. ViceShot has two halves:

| | From the `mods` folder? |
| --- | --- |
| The menu, the Free Camera, reading your speed and your wheels | Yes, that only touches the game |
| Speed Blur, Wheel Spin, Subject Light, film looks, creative blur, cinema bars | No, not properly |

The effects have to be drawn into the picture at one exact moment: before the interface and before frame generation. They also need to know how far away everything is, and what the paint and the windows mirror. Only Vodka Continued has all of that, and it has no way yet for a mod to ask for it. So ViceShot is built into it: `vodka-continued.exe` is Vodka Continued 1.1.3 with ViceShot inside.

What that means for you:

- **You can go back at any time.** Keep the original file, and give it its name back.
- **You can see what was changed.** The first commit is Vodka Continued as it was: [everything that is different](https://github.com/therealyoy0/ViceShot/compare/90df5a3...main). You can also [build it yourself](#build-it).
- **One version fits one version.** An update of Vodka Continued removes ViceShot, and needs a new ViceShot.

If Vodka Continued lets mods draw into the picture one day, ViceShot can become a file for the `mods` folder.

## Good to know

- Speed Blur is for a vehicle that moves: drive, then open the photo studio. Hold still for about half a second before you take the photo, the blur gets finer over 12 frames.
- Only tested on an RTX 4080, at 4K with HDR. AMD cards have not been tested.
- It is a modified build of Vodka Continued, not a plugin to drop in a mods folder: [here is why](#why-an-exe-and-not-a-mod).
- It is made for build 1.0.2.1 of the game. With another one, the studio's menu stays as it is.
- At 4K it uses 64 MiB more video memory, so that the settings do not change the studio's own menu.
- Thin things right beside the car, such as leaves behind a spoiler, can leave a few small marks in the speed blur.
- `LARP_PHOTO_MENU=0` (Settings > Advanced > Environment variables) gives the game's own menu back.
- Please report problems with ViceShot here, not to the Vodka Continued team.
- No game files and no NVIDIA files are included. Some of Vodka Continued's shaders in `shaders/replace` are adapted from translations of the game's own.

## Build it

The first commit is Vodka Continued as it was, all that follows is ViceShot. Most of ViceShot is in [crates/larp-studio](crates/larp-studio). On Windows, with Visual Studio's C++ tools, the Windows SDK and Rust:

```powershell
$env:DXC = 'C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\dxc.exe'
cargo build --release --locked --target x86_64-pc-windows-msvc -p larp
```

The result is `vodka.exe`, which takes the place of `vodka-continued.exe`.

## Credits and license

Based on Vodka Continued by ClemEsBot1 and contributors, which goes back to VODKA by skuza and Hustler by CoinTosser. See [native/CREDITS.md](native/CREDITS.md) and [native/NOTICE.md](native/NOTICE.md). Its own README is [README.vodka-continued.md](README.vodka-continued.md).

The Free Camera is written after [Free Camera Photo Studio](https://github.com/HTTPJXRDN/GTA-VI-Free-Camera-Photo-Studio) by HTTPJXRDN and contributors, under the [MIT license](crates/larp-studio/FREE-CAMERA-LICENSE.txt).

GPL-3.0-or-later, without warranty. ViceShot is not an official Vodka Continued release, and is not affiliated with Rockstar Games.

## AI Disclosure

- Implementation: Claude Opus 5.6 via Claude Code
- Tried in the game by therealyoy0
