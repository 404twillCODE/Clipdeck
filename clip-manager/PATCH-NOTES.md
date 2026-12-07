# Clipdeck patch notes

Newest first. The app shows the part for a new version after it updates, and keeps all of them
under Settings, Updates.

## 2.9.1 (2026-12-07)

**Rename a clip while sorting:** click its name. Something invisible was covering it before.

## 2.9.0 (2026-12-07)

**Sorting through clips uses the same player as the viewer:** black bars zoomed away, the same full screen and slim controls. Delete, Vault and Keep stay on screen in full screen.
**Going through clips runs oldest to newest**, both when sorting and with Next in the viewer.

## 2.8.1 (2026-12-07)

**Full screen no longer fades to black** or gets stuck between sizes.
**The grid slides in again** when you close a clip.

## 2.8.0 (2026-12-07)

**Angular animations** across the app: pages wipe in, cards slide in on a slant and lean when pointed at.

## 2.7.0 (2026-12-07)

**Clips are sorted the moment they are saved.** Moving on the same drive no longer copies the video first.
**Home scrolls**, with three rows of Library and two of the Vault.
**Full screen** changes in one step, and the controls swap with the thin line in one short fade.
**Black bars** are worked out as each clip arrives and remembered.

## 2.6.0 (2026-12-07)

**A slim one-line control bar in full screen.** Point at the speaker to open the volume slider.
**Black bars are zoomed away much sooner** after a clip opens.

## 2.5.0 (2026-12-07)

**Full screen fades** instead of jumping, and a double click no longer pauses the clip.
**The clips under the player are small** until you point at them, then they all grow.

## 2.4.2 (2026-12-06)

**A folder for each game no longer claims its own numbering.** The file names setting decides the names, and the numbers count up in each folder.

## 2.4.1 (2026-12-06)

**The timeline no longer slides in** when you go full screen.

## 2.4.0 (2026-12-06)

**Smoother full screen.** The picture no longer glides between sizes, and the controls fade away gently.
**Mouse side buttons:** forward goes to the newer clip, back to the older one, and they stop at the ends.
**Tall clips show whole** in previews instead of being cropped.
**Black bars are found faster and more reliably**, so the picture fills the screen sooner.
**The link to the other computer holds** while it is busy sending video.

## 2.3.1 (2026-12-06)

**The player's timeline is a plain bar again.** The row of pictures is gone from watching a clip. The editor keeps its pictures.

## 2.3.0 (2026-12-05)

**Change settings from either computer.** A computer that watches clips can now change how the other
one sorts, names, cleans up and connects to OBS. Update both. You can switch this off on the computer
with the clips, under Settings, This computer.

## 2.2.0 (2026-12-05)

**A better Settings screen.** Centred, uses the space it has, and a computer that watches clips now
has the same layout as the one that keeps them.

## 2.1.1 (2026-12-05)

**One click plays a clip again.** The bar that came up first is gone. Right-click for the actions.

## 2.1.0 (2026-12-04)

**A new logo** to match the new look: an orange corner and a purple corner around a play mark.

## 2.0.1 (2026-12-03)

**Tabbing out keeps your game.** While a game Clipdeck is sure of is running (one it knows, one you
named, or one installed by Steam, Epic and the like), another program no longer takes its place.

## 2.0.0 (2026-12-03)

**A whole new look**, with one Home showing your new clips, library and Vault.

What moved:
- **One click selects a clip** and shows a bar of actions. **Double-click** to watch.
- The top bar has no section names. Use **See all** on Home for the library and Vault.
- **Games** is a button in the library, and the library's folders run along the top.
- **Sort them** on Home starts sorting. The new-clip count left the top bar.
- Right-click has Play, Edit, Copy, Vault and Delete as icons.

Also: the player's timeline shows pictures from the clip, and sorting shows what is up next.

## 1.5.0 (2026-12-03)

**A real editor.** Press Edit to trim the ends, split, take pieces out and zoom in. **Save clip**
replaces the clip itself after a second press; **Export as…** makes a separate copy instead.
Cutting out the middle or zooming re-encodes the video; trimming only the ends does not.

## 1.4.0 (2026-12-03)

**A new look for watching clips.** Review shows the video much bigger, with Delete, Vault and Keep
under it. The player has one timeline with previous, skip, play and next in the middle, and full
screen has a floating bar. Speed is one button that cycles; frame stepping stays on the , and . keys.

## 1.3.0 (2026-12-03)

**Vault now moves the clip** instead of copying it, so it no longer takes up space twice. Undo
brings it back. Clips you vaulted before still have both files until you press Vault on them again.
Clips in the Vault are kept whole and cannot be trimmed there.

**Vault takes you to the next clip** at once, and says which clip it moved.

**Notifications fade after a few seconds.**

**The pictures in Trim can no longer be selected or dragged by accident.**

## 1.2.8 (2026-12-03)

**A proper right-click menu on clips.** Play, Trim, Favorite, Copy file, Show in folder, Rename
and Delete. Delete asks for a second press.

## 1.2.7 (2026-12-03)

**New clips show up sooner.** On Windows a small clip is sorted in about a second instead of
three, and a clip no longer waits behind a longer recording. Mac and Linux save a little too.

## 1.2.6 (2026-12-03)

**What's new is easier to read.** One update at a time, with Newer and Older buttons.

**It can always be closed.** The button could end up below the window. Escape and X close it too.

## 1.2.5 (2026-12-02)

**Long videos show hours.** The player showed an hour and a half as 86:40.2. It now reads
1:26:40.2, on Windows, Mac and Linux.

## 1.2.4 (2026-12-02)

**MKV clips play on Mac.** The Mac's web view cannot play MKV, which is what OBS records by
default. When you open one, Clipdeck now makes an MP4 copy with the same picture for the player.
Your clip is not changed. Long recordings take a moment the first time, only the last few copies
are kept, and clips on another computer are not covered yet. Windows and Linux work as before.

## 1.2.3 (2026-12-02)

**Nothing changes in how Clipdeck looks or works.** Behind the scenes, the app can now click
through its own screens (setup, sorting, library, Home, search, review, playback, trimming,
Settings) when it is started by the build servers with made-up clips, so Windows, Mac and Linux
are all checked the same way before each version is released. It cannot start for anyone else.

## 1.2.2 (2026-12-02)

**Full screen works on Mac.** Pressing F or the full screen button did nothing on a Mac. Clipdeck
now puts the window itself into full screen when the web view ignores the request, with the same
look: only the video, and the bar hides until the mouse moves. Escape leaves it.

**The window reopens where you left it on Mac and Linux.** The saved place was being ignored while
the window was still hidden, so it is now set again just after the window shows.

**Mac: fewer false "file is in use" errors.** A brand-new clip could briefly look locked while macOS
looked at it, which sometimes failed a move or an undo. Clipdeck now asks a few times before
giving up.

**Linux: video playback.** Videos did not play at all on Linux. Clips are now served from a small
local-only address that the Linux web view accepts. Checked in the finished app on a virtual
screen: a test clip plays with a moving time, and full screen plays too.

## 1.2.1 (2026-12-02)

**A balanced top bar.** Home and Library on the left, search in the middle, and the connection
button and settings on the right. Review is no longer a tab: the number of clips you haven't
looked at is on Home, and "Go through them" is on Home too. Games moved to Home: press "All
games" next to the game list.

## 1.2.0 (2026-12-02)

**A cleaner top bar.** Home, Library, Review and Games sit in one bar with a wider search. The
Computers tab is gone: press the connection button on the right (it shows "Connected" or
"Sorting") to see your computers. Review shows how many clips you haven't looked at yet.

**A Games page.** Every game that has clips, with how many. Press one to see its clips.

**Settings sorted into six groups,** each with a short line saying what it is for: Clips and
folders, Games, Recording and OBS, Storage and cleanup, This computer, and Updates and about.
Everything that was in Settings is still there, now under the group it belongs to. The sorting
changes (Review changes, Confirm and start) stay with Clips and folders.

## 1.1.1 (2026-12-02)

**A folder for each game.** Under Settings, Sorting, "Games" can now save clips as
`Horizontal / 2026-12-01 / GTA 6 / 001, 002, 003...`: each game gets its own folder inside the
day's folder, and the numbers start again in each one. It is off by default, so clips keep
saving the way they do now until you switch it on. It works with or without day folders.

## 1.1.0 (2026-12-02)

**Clipdeck now runs on Linux.** It is the same app, with the same screens and features, as an
AppImage (it updates itself, like Windows and Mac) or a .deb for Ubuntu and Debian. A Linux
computer can keep your clips for Windows PCs and Macs to watch; watching from Linux is there too
but has had the least testing. What is different there: the game name is read from the program in front on X11 (on Wayland only
for games running through XWayland), the replay key Alt+Shift+F10 needs X11, and a .deb has to be
updated by downloading the new one.

- Windows and Mac behave exactly as before, and older versions keep working with this one.

## 1.0.5 (2026-12-02)

**Full screen is just the video.** The video now fills the whole screen, and the bar at the
bottom hides while the mouse is still. Move the mouse and it comes back.

## 1.0.4 (2026-12-01)

**Steadier connections.** Clipdeck finds the other computer faster, keeps the link up when one
answer is late, and keeps video and thumbnails from slowing each other down. A connection no
longer flickers to "Not connected" after one missed check.

**The window opens as you left it.** Its size, its place and whether it was maximized are
remembered when you close and reopen Clipdeck.

**Pick the game from the icon by the clock.** The Clipdeck icon shows the game it detected. Click
it to name the game, say it is not a game, or choose the game from your open programs when none is
detected. Clipdeck remembers your choice and name the next time that program is open. (Windows.
The Mac list of open programs is not there yet.)

- Renaming a clip right after opening it no longer fails.
- Patch notes: this list, shown after each update.

## 1.0.3 (2026-11-30)

**Clipdeck now runs on Mac.** It is the same app, with the same screens and features. A Mac can
keep the clips or watch them, and Macs and Windows PCs connect to each other either way. Mac
updates install from inside the app, as on Windows.

The Mac app is not notarized by Apple. The first time you open it, choose Done, then open System
Settings, Privacy & Security, and choose Open Anyway next to Clipdeck.

Nothing changes on Windows.

## 1.0.2 (2026-11-30)

**Trimming now replaces the clip.** The part you keep takes the original's place, after a second
press. The cut footage is gone for good. A trim can start a few seconds early, on the nearest
keyframe. For a separate copy, use "Exact cut and other formats".

- Games stay detected after you tab out, while they are still running.
- Games get proper names. Fix a wrong one under Settings, Games (press Enter).
- Videos you add by indexing now show their length.
- Delete and rename no longer fail right after opening a long clip.
- Clipdeck opens on top of other windows.

Update the computer that holds your clips to use trimming from your other computers.

## 1.0.1 (2026-11-30)

- Going through new clips: sound is on, with a mute button.
- Trim, Share, Favorite and rename are right there, without opening the clip first.
- Delete, Vault and Keep stand out and light up when chosen.
- Trim offers only lengths shorter than the clip, up to the last 30 minutes of long recordings.

## 1.0.0 (2026-11-30)

- One app for every computer. At first launch choose whether it keeps the clips or watches them.
- Any number of computers on your home network.
- Versions from 1.0.0 on work with each other. Update when it suits you.
- One-press updates from inside the app.
- A new design, with back and next between clips, click-to-rename, automatic black bar removal,
  drag-to-trim and a Share window.

It replaces SpliceWren and SpliceWren Companion, keeping their library and pairing.
Sharing by link is not part of this release.
