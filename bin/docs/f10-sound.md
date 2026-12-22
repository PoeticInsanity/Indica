# Sound

`Docs / In-game menu (F10) / Sound`

Where the sound plays, how loud, and what to do when it crackles.

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Output device** | If you unplug it, Windows default plays. Switching cuts the sound for about 1 s. | Windows default, or an output Windows lists | Windows default | at once |
| **Volume** | The same as the game's slider in Windows' volume mixer. | 0% to 100%, by 5 | 100% | at once |
| **Mute in the background** | Silent while another window is in front. | Off, On | Off | at once |
| **Speakers** | Auto: those of your device. Switching cuts the sound for about 1 s. | Auto, Stereo, 5.1, 7.1 | Auto | at once |
| **Audio latency** | Safe adds 43 ms, against crackles when the processor is busy. | Auto, Low, Safe | Auto | at once |

When the sound plays on another output than the one you chose, a line under **Output device** says which. Either yours is unplugged, or it refuses the game's sound: some virtual outputs do, and any output can while another program keeps it for itself. The game asks an output that refuses again after 5, 15 and 60 seconds, then every minute, and goes back to it by itself.
