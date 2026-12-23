# Coroq 1.4.1

Stable channel · 23 December 2026

## Changed

- Less delay with generated frames (DLSS or FSR): the game now computes each picture just before the graphics card needs it. On a GeForce RTX 5080 with DLSS Quality, Ray Reconstruction, DLSS 5 and one picture out of two generated, the time from computing a picture to showing it went from 92 to about 70 ms in the city, and from 98 to about 80 ms on the fast road.
- Nothing to turn on: Coroq does this as soon as it generates pictures, on GeForce, Radeon and Arc cards, even with low latency set to Off. It only stands aside while Anti-Lag 2 or XeLL is at work.
- That shorter delay costs about half a computed picture per second, out of about 40.
- While Coroq shortens the delay this way, the advanced view of F9 shows its name where it showed Reflex. Reflex stays on.
- On AMD and Intel cards, F10 and the launcher say when Coroq's own low latency is at work, beside Anti-Lag 2 or XeLL.
- Changing the DLSS, FSR or XeSS mode while playing froze the picture for 0.9 to 2.5 seconds on a GeForce RTX 5080, then made it stutter. The stop now lasts 0.6 to 1.2 seconds there, and DLSS 5 keeps its model loaded. A few jolts can remain in the seconds that follow.
- The game should start a little sooner: the launcher takes less time to check the prepared shaders, and the engine to read the game's code.
- XeSS, which Auto takes on an Intel Arc, now gets ready during the loading. It did so at the first picture of the world, and the game stood still meanwhile.
- While Windows enlarges the page file, more memory now stays free for the game and your other programs. Coroq then holds what the game gives back, so that Windows does not shrink the file and start again.
- With a nearly full graphics card, the game should wait less at speed: the PC memory that carries data to the card is given back sooner and made in smaller pieces.
- DLSS Ray Reconstruction takes a little less of the graphics card's memory: copies of the picture that are no longer needed are given back.
- DLSS 5 now counts on the memory it really takes, about 150 MB less than before, so it fits a little more often on a nearly full card. The launcher shows the right figure.
- With upscaling off, F10 writes the size of each of the game's render scales beside it, as the launcher does.
- The help of Frame Warp says what it changes for you, and that of the game's anti-aliasing says that 0 turns it off.
- The shaders prepared with 1.4.0 stay ready: this update does not prepare them again.

## Fixed

- After a fault in one of the game's scripts, the game went on but the mission could stay stuck. The script can now go on too.
- A script fault also left behind what the script had taken: after many of them, the game could stop by itself. It is now given back.
- The render size written in F10 and in the launcher could be a few pixels off. It is now the one the game uses, for every upscaling mode and every percentage.
- With upscaling off and frame generation on, F10 said DLSS on every card, and the launcher FSR on an Intel Arc. Both now name the upscaler that really runs.
- Frame Warp stops while F10 is open, so F10 always said that it was paused. It now says whether it works in the game.
- When DLSS 5 pauses, F10 names the right cause. It blamed the card's full memory even when other programs held it, or when the card was slowed down.
- RTX 40: F10 names its own setting that unlocks ×3 and more, instead of sending you to the launcher.
- Series S: the PS5 Pro preset left the list without a word. It stays there, dimmed, and says to choose Series X first.
- F10: the end of a long search stays in view while you type, and a long value is no longer cut.
- Launcher: after a choice in a list, turning the wheel or typing a letter could change that choice without a word. The wheel now moves the page, and a letter only opens the list.
- Launcher: a search in the settings that finds nothing now says so in the middle of the page. In the log window, the dot of a game in progress is green, no longer a red that looked like an error in the light theme.
- A language chosen in F10 also changes the launcher once the game ends, even when its window shows another game. It could wait until the launcher's next start.
- Skipping the setup at the first start left the game without the settings advised for your PC. It now gets them, as when you go through it. A launcher already installed keeps its settings.
- When an antivirus blocked an update while it was being prepared, the launcher started over every ten minutes. It now tries twice, then waits until you choose Check now.
- F10 with RR reflection denoisers on Strip: when Ray Reconstruction missed a few pictures, the reflections stayed noisy for a moment. The game's denoisers now come back sooner.

## Known issues

- The shorter delay with generated frames has been measured on a GeForce RTX only. The method does not depend on the maker of the card, but its effect on AMD and Intel cards is not known yet.
- The shorter delay does not act with DLSS frame generation on an RTX 20 or 30: Reflex keeps its role there.
- DLSS 5 has still not been tried on a real RTX 40, only on an RTX 50 standing in for one. If you have an RTX 40, tell us what F10 says under DLSS 5.

# Coroq 1.4.0

Stable channel · 23 December 2026

## New

- DLSS 5 can run on RTX 40 cards, as an experiment. It is off by default, and NVIDIA only offers it on RTX 50. NVIDIA's file stays as it is: the model's programs are made for your card during the loading. When it cannot run, F10 says why.
- On an Intel Arc, Auto generates frames with XeSS when frame generation is on as the game starts: up to three for each frame drawn. FSR made only one.
- Frame Warp (experimental, off by default) is offered on every card. The engine turns the picture itself and needs nothing from NVIDIA for it.
- The performance panel (F9) and the benchmark show the temperature and the clock of AMD and Intel cards too.
- Settings › This PC says when Windows' power mode slows the processor down, when the screen is plugged into the wrong graphics card, and when it runs below its best refresh rate.
- The search of the settings also finds a setting that another one hides. It says which one hides it, and takes you there.
- When a picture is too heavy for the card, the button of the warning opens the very setting to lower.
- On the Overlay page of F10, hold C, or LT on a controller, to see the game with the F9 panel at its place while you change it.
- Full-resolution reflections can be chosen on Series S too, with ray tracing on.
- On the command line, coroq-cli settings shows and changes every setting of the game pages.

## Changed

- The game runs faster, most of all in town and at speed: preparing each picture takes less of the processor's time. Without upscaling on a GeForce RTX 5080, the city went from 54 to 59 FPS, and the fast road from 47 to 52.
- The first time DLSS runs on an RTX 50, the game no longer stands still for 9 to 14 seconds at the entry into the world. The driver's work is done during the loading.
- The launcher no longer takes 2 to 3% of the graphics card while you play: its animations stand still behind the game.
- The brightness and the HDR sliders of the game's own menu and those of F10 are now the same settings: the last choice wins, and it is kept.
- Each console keeps its own prepared shaders: going back to one already prepared finds it ready.
- Going through the upscaling modes makes the picture's memory again only once, after the last step, instead of at every step.
- Intel Arc: the characters are posed side by side on the card, no longer one after the other.
- An upscaling mode left alone is the one advised for your graphics card, in the launcher, in F10 and in the picture. It was Quality on every card.
- F10 and the launcher name, order and explain the choices of a setting in the same way, and a preset counts the same changes in both.
- On a PC with 24 GB of memory or less, the Maximum shader preparation, and the one you wait for before playing, now use the whole processor.
- When Windows manages the page file, Coroq asks for more room in it before memory runs out.

## Fixed

- Series S: with upscaling off, the edges were stair-stepped. They are smooth again, as on the console.
- Radeon: with ray tracing, a shape still loading could stop an RX 6000, and the plants thrown up by a car could hang an RX 7900 XT.
- When a shader was missing, because the PC ran out of memory or the card refused it, the card could receive a meaningless amount of work and freeze the game. Such an amount is now left out.
- On a PC with plenty of free memory, the game could draw fewer objects at high speed. Since 1.3, the memory kept ready for what loads on the way had grown too large.
- Intel Arc: too many shaders were compiled at once, which could hang a B580 on a PC with 16 GB of memory. In town, on a B580 or a 140V, the game no longer waits for the card in the middle of each picture.
- FSR could draw a corrupted picture after a change of size.
- Tattoos, badges and other marks on characters could be missing, or the skin black, on a PC short of memory.
- With ray tracing off, the light measured indoors was close to zero, and the phone's screen too dark.
- Far buildings could blink in reflections with Series S, or with Low ray tracing quality.
- A processor's own graphics chip was given 64 to 210 MB for its textures. The memory it shares with the PC now counts.
- Laptops with two graphics chips: the engine could take the wrong one for the screen's, and frame generation could restart in a loop.
- A PC of 16 GB was taken for a smaller one when its processor keeps some memory for its graphics: less memory for streaming, or Series S advised.
- GeForce GTX 16 cards were taken for RTX 20: DLSS was chosen for them, which they cannot run.
- Console can be changed in F10 even in a game started by the launcher.
- A language chosen in F10 while the launcher was closed was put back at its next start.
- Choosing a wide monitor in the launcher set the aspect ratio to 16:9.
- The F9 panel and the keys could go back to their defaults for a second while another program held the settings file.
- Frame generation pauses in the game's menus on every card. Only RTX 20 and 30 did it before, though the option was shown for all.

## Known issues

- DLSS 5 on RTX 40 has been tried on an RTX 50 standing in for one, not yet on a real RTX 40. Tell us what F10 says under DLSS 5 on yours.

# Coroq 1.3.2

Stable channel · 23 December 2026

## Changed

- Upscaling mode opens as a list in F10 and in the launcher, with the size each mode renders.
- The page bar of F10 is animated: the marker slides to the page you choose.
- What's new and About have a new layout, and the rounded corner beside the launcher's side bar is back.
- The launcher's animations are shorter: a page shows as soon as you open it.
- When Windows refuses the settings file, F10 and the launcher say which one it is.
- With Series S as the console, F10 can change the aspect ratio too, as the launcher already could.
- On the command line, an upscaling mode and a sharpness can be set with XeSS too.
- The program icons show the logo alone, without the copper square behind it.

## Fixed

- Closing the game with F10 open lost the choices that were waiting for Apply. They are now saved for the next start.
- In the game's own pause menu, changes made on the Settings page were lost when the window was closed with that page still open. They are now saved before it closes.
- With the F9 panel shown, it moved behind the glass of the F10 menu, and the menu lost its frame rate. F10 now looks the same with or without the panel.
- The launcher took a settings file it could not read for a missing one, and your next change wrote the defaults over your settings. It now tries again, then says why it cannot read it. A damaged file is kept aside.
- If an antivirus or another program held the settings file as the game started, the game ran with the default settings and never read your F10 choices again. It now waits for the file. If Windows still refuses it, your settings apply all the same, and the launcher adds your F10 choices to the file after the game.
- After a resolution was chosen in the launcher, F10 locked its own Resolution row. A size chosen in F10 did not show in the launcher.
- When no upscaling mode was chosen, the menus said Quality but the game rendered at Performance. It now renders at Quality. Choose Performance to get the previous frame rate back.
- Changing presets could turn NVIDIA Reflex off, and sometimes upscaling too. In the launcher, resetting Upscaling also turned it off.
- Of several choices applied together in F10, one could be left out without a word, such as ×4 frame generation chosen along with DLSS.
- When no aspect ratio was chosen, the launcher showed 16:9 although the game takes your screen's shape, and its reset button wrote 16:9. It now shows Screen, as F10 does.
- A setting put back to its default in F10 still counted as a change in the launcher.
- In F10, the panel's Background opacity did not start from the value in use: one press lost its default, 88%.
- Shaders found during a game could wait until the next launch, which then opened the preparation window. They are now prepared right after the game.
- A preset that holds Ray Reconstruction could not be imported.
- F10 could refuse every choice of the Display and Sound pages, when that part of the settings file was empty.
- A key changed in the launcher at the very moment the game saved its settings could be lost.
- When the settings could not be saved, Restart the game in F10 did nothing and did not say why. It now does.

## Known issues

- Choices that an earlier version has already lost do not come back. Please make them once more.

# Coroq 1.3.1

Stable channel · 22 December 2026

## New

- Texture sharpness, a new setting in F10 and in the launcher, applies while you play: Sharp, Soft for less shimmering on fine patterns, or Off.
- Full-resolution reflections, with ray tracing and Series X as the console: sharper, at a lower frame rate. They are off by default, and apply the next time the game starts.
- From the next version on, an update usually downloads only the files that changed. From 1.2.9 to 1.3.0, that would have been 26 MB instead of 445.
- F10 says which sound output plays when it is not the one you chose, and why.
- After a crash in the NVIDIA driver with frame generation off, the launcher says what helps: updating the driver and, if it happens again, turning on Developer Mode in Windows. A button opens the right page.

## Changed

### Performance and memory
- DLSS 5 (experimental, RTX 50 cards) loads in the background, during the loading screen when there is room for it. Before, the picture stopped for 0.1 to 0.3 seconds each time. With DLSS upscaling or DLSS frame generation, that still happens when you change the DLSS 5 working size while playing.
- DLSS 5 on Auto keeps its other sizes ready when there is room, so going from one to another is immediate.
- Nearly full graphics card: an emptied block of textures is reused, and objects that go to the PC's memory take small blocks. Making a large block held the game for 20 to 110 ms each time.
- PCs with more than 24 GB of memory: when Windows runs short of it, the textures kept in reserve go first, so DLSS 5 pauses less often.
- In dense streets, the processor has less to do for each picture: about 9% more frames per second downtown where it sets the pace.
- While no controller other than Xbox's or PlayStation's is connected, the engine looks for one 62 times a second instead of 1,000.

### Sound
- When the output you chose refuses the game's sound, the game asks again by itself and goes back to it once it accepts.

### Launcher, F10 and controls
- When DLSS, FSR, XeSS or frame generation is not available, F10 and the launcher say why in your language.
- What the frame rate limit counts, displayed or rendered frames, is chosen right under the limit again, in the quick settings too. It only showed in Graphics, with frame generation on.
- The frame generator and automatic generation can be chosen again before generation is turned on. With ray tracing off, Ray Reconstruction stays in the list, locked, with the reason.
- In French, one word for one thing in the launcher, F10 and the guides. In every language, units, dates and keys are written the usual way.
- In a small window or at a large display scale, the launcher shows whole words, and the list of settings has more room.
- In the launcher, pages, tabs and settings glide into one another. On a game's page, its picture, its cover and the Play button follow.
- Key files accept MB4, MB5 and Bksp for Mouse4, Mouse5 and Backspace.

## Fixed

### Crashes and content
- The game could fail to start when shaders were left to prepare, with Load the shaders at game start on: the preparation window stopped the launch.
- The game could close when it looked for the ground under a character, for example during a teleport.
- The game could close when it changed content while part of its navigation data was still in use.
- After a change of game mode, content loaded again could lack some of its files.
- Some crashes left a report of a few lines only, which said little about their cause. They now leave a full one.
- A save made while the game was closing, or held for long by an antivirus, could be left unfinished. The game now waits for it longer before it ends.
- An old save folder put back beside the save in use was deleted at the next start. It is now kept aside, whole.

### Picture and video memory
- A texture refused when memory ran short stayed black or blurry until the game loaded it again. The engine now asks for it again once there is room.
- With DLSS Ray Reconstruction, reflections on water could shimmer at night.
- With DLSS Ray Reconstruction, many pictures went without the distance of what the reflections show. They now have it too.
- With DLSS 5 on, Restart the game in F10 brought it back without DLSS 5.
- On a card without enough memory for it, DLSS 5 was loaded and removed again and again, with a hitch each time. It now comes back only once there is room for it to stay.
- On a card with 10 GB or less, the city could drop to 1 or 2 frames per second when Windows was almost out of memory. What does not fit on the card now still goes to the PC's memory.
- Windows can report a video memory budget of zero for a moment. The game then took the card for full.
- Screens wider than 16:9: the choices that open beside an object, such as a fridge or a shop counter, could be out of place or cut off.
- The Texture level bias setting is gone: it changed nothing in the game.

### Sound
- Going through the sound outputs in F10 with the arrows left the sound on the first of them.
- In Chinese, the name of a sound output could show a question mark in place of a character.

### Controls
- The camera could stop following the mouse, until the game was restarted, after an overlay opened and closed in less than a second.
- The mouse movement made during a short hitch was lost, and the view did not turn. For hitches of up to a quarter of a second, it now turns as soon as the picture resumes.
- Held all the way down, L2 and R2 of a DualSense or a DualShock 4 could stop just short of the full value.
- With the arrows, the internal resolution got stuck at 77%: at that value, its row went away from under the cursor.

### Launcher, reports and F9
- The simple view of F9 went on showing a memory alert closed with F11.
- When an antivirus held or removed an update, the launcher said that it was not a Coroq package. It now says what happened.
- The launcher could say that Coroq's NVIDIA profile was missing or changed, and ask for administrator rights, when nothing was wrong with it.
- Reports could keep an IPv6 address, in whole or in part. Every form of these addresses is now masked.
- Behind a maximized launcher, a Windows taskbar that hides itself no longer came up.
- In the launcher, an outline appeared around whatever you clicked, and was cut at the top in the side bar. It now shows only with the keyboard or a controller, and in full.

---

# Coroq 1.3.0

Stable channel · 22 December 2026

## New

### Launcher
- A redrawn launcher, with one Play button for each game. When a repair, an update or the shaders have to come first, the button says so and does it.
- A Performance tab on each game's page: live figures for a second screen, your benchmark runs, two runs side by side, and past sessions.
- Repair compares Coroq's files with those of its version and replaces the missing or damaged ones. Your games, saves and settings are left alone.
- When the game stops, the launcher says what happened and what to do, in your language.
- In Settings, you choose the update channel, whether a new version is downloaded, only announced or not looked for, and whether What's new opens after an update.
- Saves: export several at once, name your copies and delete a single one. Mods: drag them into their load order, and see why one did not load.

### Performance panel (F9)
- F9 shows the frame rate in large figures, with the curve of frame times, the 1% low and, in orange, what holds the game back. Its advanced view follows the picture from its render size to the screen.

### In-game menu (F10)
- F10 has seven pages, the settings you change most first, and a search over all of them. On Graphics and Display, hold C, or LT on a controller, to see the game while you change a setting.
- Presets for the whole picture, in F10 and in the launcher: Console, Balanced for your PC, Quality, Performance, PS5 Pro and your own. Undo brings back what you had.

### DLSS 5
- DLSS 5 (experimental, RTX 50 cards): every setting applies while you play, with a strength and up to three passes. Auto lowers its working size when the card cannot keep up.

### Controls
- Planes and helicopters turn with A and D without opening the phone. Roll and fire can have their own keys in flight.
- DualSense (experimental): the game's PS5 haptics, by cable or Bluetooth, to turn on in Controls.

### Picture
- An option removes the black bars of cutscenes, from the next launch.

## Changed

### Performance
- Less work for the processor in each frame, mostly where the game draws a lot, as in town.
- The game keeps its processor cores while textures load, mostly on processors with six cores or fewer.
- PCs with 16 GB of memory: the game no longer treats memory as full while Windows can still give it more. F9 stops warning about it, textures kept ready stay in memory, and shaders get more of the processor while the game loads.
- PCs with 24 GB of memory or less: the code of the shaders leaves memory once the graphics card has it, about 500 MB in the sessions measured. When memory runs out, the driver's shader cache leaves it too.
- Unpacked game files are no longer kept on the drive, where they took up to 8 GB: in our measurements, they made nothing faster. The space comes back the next time the game starts.
- NVIDIA cards: when the driver keeps a large shader cache, it opens while the game starts and no longer while you play. The start window says so.
- The video memory of a paused upscaler, frame generation or DLSS 5 is kept for its return.
- When video memory is full, Windows can move a small part of it out instead of a large block, and the game asks for it back once there is room.
- Cards with 12 GB: working images the game never uses at the same time share their video memory, which leaves more for textures.
- RX 6000 cards: two shaders of the game's indirect lighting no longer reach the driver in a form it runs slowly.
- With XeSS chosen and frame generation off, the game no longer goes through Intel's output code, which cost about 2 FPS out of 49 where it was measured. Reflex or Anti-Lag 2 works meanwhile on NVIDIA and AMD cards.
- Every processor runs the same engine again: the ones built for AMD Zen 4 and Zen 5 made no measurable difference. Coroq takes 80 MB less on the drive.

### Picture and weather
- Rain falls outside missions too when the weather is wet, under a sky that follows it. F10 and the launcher can turn it off.
- Tree quality at High and Ultra keeps detailed trees farther away. Until now, both gave the game's own distance.
- FSR and XeSS are told where glass, particles and moving lights are in the picture.

### In game
- Intro movies no longer play by default. To see them, turn off Skip intro movies on the System page, in F10 or in Game settings.
- Notices come one at a time, at the top of the screen, and say what happens and what to do.
- While a benchmark measures, the game shows only the time left. The result then stays for ten seconds.

### Launcher and shaders
- You can play as soon as the Essential shaders are ready. The others are made in the background and wait while you play.
- Game settings in the launcher and F10 have the same pages, names and presets.
- At its first start, the launcher opens in Windows' language, or in the one picked in Setup.
- The launcher waits until the game ends to look for updates and download them.
- The shaders are prepared once more after this update. From now on, an update that does not change them no longer asks for it.

## Fixed

### Crashes and freezes
- The game closed by itself when no picture came for 30 seconds, for example during a long load on a busy PC. It now waits up to two minutes.
- The game could close at its start, just before the loading screen.
- The game could freeze or close when a very full scene went past the limits of its own lists.
- The game could freeze for seconds, or for good, when its threads held every processor core while they waited for each other.
- The game could close when it looked for a part of a character, a vehicle or an interior that was not there, for example while loading or in a long session.
- The game could close when it unloaded content that was still in use, for example while a save was loading or the game mode changed.
- The game could close or freeze when two of its tasks changed the body of the same dented vehicle at once.

### Performance
- With video memory nearly full and Windows short of memory, the game could give back space it had just made ready for textures, then stutter to make it again.
- Cards under 10 GB: a texture budget put back to its first choice in F10 no longer went down when video memory ran short. That choice, now called Adaptive, works again.

### Sound
- The game closed about fifteen seconds after its start, or after a change of sound output, when no output took its sound.
- No sound on outputs that refuse spatial sound, as some virtual ones do. The game plays there in stereo, or on another output, and says which.
- Center, bass and rear speakers of a 5.1 output stayed silent while headphones, or a controller by USB, were plugged in.

### Picture
- Clothes, signs, tires and roads were blurrier than the game intends, above all with DLSS, FSR or XeSS. They are sharp again.
- A frame could be drawn from data two or three frames old, shadows included.
- Windows of buildings, even near ones, and distant lamps could all light up in the same white at dusk and at night. Each window now has its own color, and some stay dark.
- A calculation error could make bright and dark specks flash on roads under headlights and street lamps.
- HDR: on a screen dimmer than the Highlights setting, the sun, lamps and neon lights lost their detail and turned white.
- Windows and windshields were black when the camera was under water.
- Flowers and other small things near you could vanish for one frame.
- The picture turned brighter or darker at once when the phone came out or went away.
- Objects could appear or vanish at once at the end of their fade, and hair could flicker at a low frame rate.
- FSR Ray Regeneration: reflections went back to noise when the camera turned a little fast.
- Global illumination quality on Low: indirect light could crawl with grain, because each frame started from nothing.
- Cards with 8 or 10 GB: colored stains could appear at night after a settings change made while the card was nearly full.
- DLSS 5 could come back from a pause before its video memory was free and pause again, or stay off for the rest of the session when the paging file was nearly full.

### Controls
- The camera could stop following the mouse, until the game was restarted, after an overlay had been opened and closed twice. The mouse wheel could bring up the wrong weapon when you turned it back.
- At pool, the keyboard could not move the cue ball straight.
- On the Controls page, keys had English names in every language. Their names are now translated.

### Performance panel and benchmark
- F9 could name the wrong limit, for example the graphics card while it was waiting for the processor.
- With some frame generators, F9 and the benchmark did not count the generated frames as displayed. A long hitch during a benchmark could also crash the game.

### Launcher and shaders
- A notice of possible stutter came at every start, even with all the shaders ready.
- The button that prepares the shaders of every game only opened a page. The launcher could close when the engine gave no count of the shaders to prepare.
- Reset to defaults left many settings unchanged. It now resets them all; language, console, keys, buttons, saves and mods stay as they are.
- Coroq took a folder made by hand among the saves, such as Backup, for a save of an old version, and deleted it with all it held the next time the game read its saves. Such folders are now left alone.
- The launcher listed folders copied by hand among the saves as more saves, and deleting one of them could delete every save (the copy made just before kept them). It now lists and deletes only the game's own.
- When old copies of saves were cleared away, those you had made or named went too. They now stay until you delete them.
- When the automatic copy of your saves failed, the game did not start. It now does, and the launcher says that the saves were not copied.
- While a game ran, exporting saves or photos and naming a copy did nothing. They now work; only a new copy has to wait for the end of the game.
- Setup: Windows could list Coroq twice, a launcher hidden near the clock had to be closed by hand, and a folder that already held Coroq could get a second copy inside.

---

# Coroq 1.2.9

Stable channel · 22 December 2026

## Changed

- RTX 50: ray tracing structures use more video memory, to avoid losing the graphics device.
- Shader Preparation runs once more after the update.

## Fixed

- Judder with frame generation when the graphics card is at its limit, for example with DLSS 5.
- Reflex could stop reading latency after a loading screen, until the game was closed.
- Flicker of lighting, cars and textures with frame generation or when video memory is full.
- Objects that could be missing for a moment while the world loads.
- Lost graphics devices with ray tracing on RX 6000 cards, and in the world on RX 7000 cards.
- An update interrupted by a shutdown is finished or undone at the next start.
- The version before an update is kept from the first online update on, so you can go back to it.
- Import from Kelvaroq: a save you already play in Coroq is left alone, and an interrupted import starts again.
- Discord shows Coroq's name and logo.
- `coroq-cli` commands print in a terminal again.
- What's new shows the release notes, offline too.

---

# Coroq 1.2.8

Stable channel · 21 December 2026

## New

- AMD Zen 4 processors, such as Ryzen 7000 and 8000, get an engine built for them.
- DLSS 5 (experimental, RTX 50, off by default): NVIDIA's signed library now ships with Coroq.
- Import from Kelvaroq: at first start, settings, library and saves left by Kelvaroq are copied to Coroq.

## Changed

- Frame Warp warps every shown picture, real or generated, and redraws the interface on each one.
- With Frame Warp on, RTX 20 and 30 cards use FSR frame generation.
- Shader Preparation runs once more after the update.

## Fixed

- Artifacts with DLAA, frame generation ×2, Reflex and Frame Warp, most visible in fog and haze.
- Shadows that flickered or jumped in game.

---

# Coroq 1.2.7

Stable channel · 20 December 2026

First release of Coroq, a fork of Kelvaroq. Changes are listed against Kelvaroq 0.3.1-test.46. The game runs with fewer stutters and stops, and the picture is cleaner.

## Changed

### First start
- The launcher is `Coroq.exe`, the command line tool `coroq-cli.exe`, and its MCP server is named `coroq` (`coroq-cli mcp --install <client>`). Environment variables start with `COROQ_`.
- At first start, settings, library and saves left by Kelvaroq are copied to Coroq's folders. Shader Preparation runs once on every graphics card, and the pipeline cache is built anew.

### Performance
- Less processor time per frame, most of all in towns and interiors.
- Faster translated shaders on every graphics card.
- PCs with 24 GB of memory or more: a lighter way to bind textures and buffers, and a faster memory allocator.
- Fewer waits between the processor and the graphics card.
- Faster loading and streaming: game files go through the Windows file cache, and decoded data stays in memory.
- Texture detail is unpacked on the graphics card. Logging and audio decoding cost less.
- Shaders the game needs first are compiled first, and Shader Preparation uses several processes.
- Resizable BAR is used by default on PCs that have it.
- AMD Zen 5 processors get an engine built for them.

### Picture
- DLSS defaults to Quality. With no resolution chosen, the output is 1440 lines high.
- 16× texture filtering by default.
- Calmer, less grainy ray-traced lighting indoors.
- Ray Reconstruction stays off by default. When turned on, it gets better input and keeps the game's own reflection denoising.
- Frame generation: less smear on fast turns, and paused in menus.
- New HDR controls.

### Graphics cards
- NVIDIA: smaller ray tracing structures.
- Intel Arc: lighter command lists.
- 8 GB cards: no longer held to 1080 lines, less memory used for copies and constants, and a video memory gauge.

### Controls
- New keys: sprint, walk, aim (hold or toggle), free cursor and first person.
- Scope sensitivity and steady aim.
- Mouse steering for each kind of vehicle.
- Stick curves, the DualSense touchpad and the controller battery level.
- Walk speed setting.
- Swapped mouse buttons in Windows are respected.

### In-game menu (F10)
- F12 takes screenshots.
- Performance alerts, and the "Limited by" line shown by default.
- First-person view, and field of view on foot and in vehicles.
- Frame limits in the background and with variable refresh rate.
- Film grain, lens flares, draw distance up to 150 % and skip intro movies.
- HDR highlights, shadow depth and brightness.

### Launcher
- New layout: a games rail, tabs and a home page.
- PC checks: Resizable BAR, memory speed, graphics timeout, hard drive and conflicting software.
- The crash card names the module at fault.
- Saves show progress and play time, and saves left by other programs can be imported.
- Phone photos, screenshots, past sessions, and a components page with Repair.
- Desktop and Start menu shortcuts, and Play once without mods.
- Presets show which one is in use and can be renamed.

### Messages and command line
- A clear message when the processor lacks the instructions the engine needs.
- Every error starts with a code, such as `gpu.device-lost`, then says how to repair it. `coroq-cli explain <code>` says more, and `coroq-cli schema` lists the codes.
- Log lines read the same everywhere: time, level, subject, then plain words.

## Fixed
- A stop at start that happened about once in 22 launches.
- A shader that fails no longer ends the session.
- The game recovers when storage or video memory refuses a request.
- Damaged shader cache entries are rebuilt.
- The short hitch every five seconds while driving.
- Black bars in the sky at dawn and dusk, blocks in sun shadows, squares in fog and indoors, blocky lamp shadows, black skin, dark interiors and flickering distant windows.
- Backlit hair no longer glows, and smoke no longer blinks.
- The dim picture at start with HDR.
- Frame generation comes back after Alt+Tab.
- AMD: hangs when entering the world on RX 7000 cards, and with seven older shaders on RX 7000 and RX 9000 cards. RDNA 4 effects are back.
- Intel Arc: glass and hair are drawn again.

## Known issues
- The first start copies the data left by Kelvaroq. With many benchmark results, it takes a moment.
