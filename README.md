# ViceShot

A free camera, speed blur, spinning wheels, a light for your car alone and film looks, right inside GTA VI's own photo studio.

ViceShot turns the game's photo studio into a full one. There is no extra menu to open: everything sits in the studio's own menu, in clearer tabs.

**Since 2.0.0 it is a real mod:** one file in the `mods` folder. It no longer replaces anything of Vodka.

## What it adds

- **Free Camera**: leaves the character behind and flies anywhere, at the speed of the studio's own Camera Speed setting
- **Speed Blur**: the scenery streaks past your vehicle, by how fast it really goes, and the car stays sharp
- **Wheel Spin**: the wheels of the last vehicle you drove look like they are turning, tyres included
- **Subject Light**: brightens or darkens the last vehicle you drove, and nothing else
- 7 moods (Teal and Orange, Golden Hour, Neon, Noir...), clarity, vibrance, faded blacks, film halation
- Black and white with colored filters, split toning, light leaks, camcorder look
- Creative blur (miniature or edges) with round, hexagon, octagon, star or heart lights
- Anamorphic flares and cinema bars (1.85 to 2.76)

In English and French, following the game's language.

## Requirements

- Build 1.0.2.1 of the game
- One of these:

| | Tried in the game |
| --- | --- |
| [Vodka Continued](https://git.gtahub.st/ClemEsBot1/vodka-continued) 1.1.4 | Yes, with its native engine. ViceShot loads with the normal one too, but the effects have not been tried there |
| [Vodka Reborn](https://github.com/leoH967/VodkaReborn) 1.1.0 | Yes |

- **DLSS** switched on, at any quality. Without it, or with FSR or XeSS, you have the menu and the Free Camera, but no effects

Other versions of the two may well work: ViceShot looks nothing up in Vodka's own program. They have not been tried.

## Install

1. Close the game.
2. Copy `ViceShot.dll` of the [latest release](https://github.com/therealyoy0/ViceShot/releases/latest) into the `mods` folder, beside `vodka-continued.exe` or `vodka-reborn.exe`. Make the folder if it is not there.
3. Start the game as usual, and open the photo studio.

**To remove it:** close the game and delete `ViceShot.dll`.

**Coming from 1.0.0?** Remove that one first: delete its `vodka-continued.exe` and give `vodka-continued.exe.original` its name back.

Photos go to the `screenshots` folder of Vodka's data, as PNG.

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

## How it works

Vodka loads the files of its `mods` folder early, and only later asks NVIDIA's library for its functions by name. ViceShot stands in between:

- **The effects**: once DLSS has written its picture, ViceShot draws on it. That is before the game's interface and before frame generation, and DLSS is told how far away everything is, which Speed Blur needs.
- **The menu, the Free Camera, your speed and your wheels**: they go into the game's program in memory, once it is loaded and before any of it runs.

No file is changed: not the game's, not Vodka's, not NVIDIA's. With no effect chosen, the picture stays as it was.

## Good to know

- Speed Blur is for a vehicle that moves: drive, then open the photo studio. Hold still for about half a second before you take the photo, the blur gets finer over 12 frames.
- With Ray Reconstruction, what the car's paint mirrors streaks too. What its windows mirror does not.
- Thin things right beside the car, such as leaves behind a spoiler, can leave a few small marks in the speed blur.
- Only tested on an RTX 4080, at 4K with HDR.
- With another build of the game, the studio's menu stays as it is.
- `ViceShot.log`, beside the mod, says what it did. Please add it when you report a problem.
- `LARP_PHOTO_MENU=0` (environment variable) gives the game's own menu back.
- Please report problems with ViceShot [here](https://github.com/therealyoy0/ViceShot/issues), not to the Vodka Continued or Vodka Reborn teams.
- No game files and no NVIDIA files are included.

## Build it

On Windows, with Visual Studio's C++ tools, the Windows SDK and Rust:

```powershell
$env:DXC = 'C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\dxc.exe'
cargo build --release --locked --target x86_64-pc-windows-msvc -p viceshot-mod
```

The result is `target\x86_64-pc-windows-msvc\release\ViceShot.dll`. The mod itself is [crates/viceshot-mod](crates/viceshot-mod); the menu, the camera and the effects are in [crates/larp-studio](crates/larp-studio).

ViceShot 1.0.0, which was a build of Vodka Continued 1.1.3, is the tag [`v1.0.0`](https://github.com/therealyoy0/ViceShot/tree/v1.0.0). What changed since is in the [changelog](CHANGELOG.md).

## Credits and license

ViceShot uses parts of Vodka Continued by ClemEsBot1 and contributors, which goes back to VODKA by skuza. The Free Camera is written after [Free Camera Photo Studio](https://github.com/HTTPJXRDN/GTA-VI-Free-Camera-Photo-Studio) by HTTPJXRDN and contributors, under the [MIT license](crates/larp-studio/FREE-CAMERA-LICENSE.txt). All of it is in [CREDITS.md](CREDITS.md).

GPL-3.0-or-later, without warranty. ViceShot is not made or endorsed by the teams of Vodka Continued or Vodka Reborn, and is not affiliated with Rockstar Games.

## AI Disclosure

- Implementation: Claude Opus 5.6 via Claude Code
- Tried in the game by therealyoy0
