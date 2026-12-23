# Sound

`Docs / In-game menu (F10) / Sound`

Where the sound plays, how loud, and what to do when it crackles.

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Output device** | If it is unplugged, the Windows default takes over. Changing it cuts the sound for about a second. | Windows default, or an output Windows lists | Windows default | at once |
| **Volume** | The same as the game's slider in Windows' volume mixer. | 0% to 100%, by 5 | 100% | at once |
| **Mute in the background** | Silent while another window is in front. | Off, On | Off | at once |
| **Speakers** | Auto follows the output device. Changing it cuts the sound for about a second. | Auto, Stereo, 5.1, 7.1 | Auto | at once |
| **Audio latency** | Safe adds 43 ms to prevent crackling when the CPU is busy. | Auto, Low, Safe | Auto | at once |

When the sound plays on another output than the one you chose, a line under **Output device** says which. Either yours is unplugged, or it can't play the game's sound: some virtual outputs can't, and no output can while another program has exclusive use of it. The game tries your output again after 5, 15 and 60 seconds, then every minute, and switches back to it by itself.
