// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class LiveFeedChecks {
    static string LiveDoc(long at,int pid,long end,IEnumerable<double> frames) {
        return "{\"format\":\"coroq-live\",\"version\":1,\"at_ms\":" + at + ",\"pid\":" + pid + ",\"fps\":43.1,\"console\":\"series-x\",\"panel\":{\"rendered_fps\":43.0,\"displayed_fps\":129.0,\"frame_ms\":23.2,\"latency_ms\":47.3,\"latency_estimated\":true,\"low1_fps\":31,\"low01_fps\":24,"
            + "\"longest_ms\":41.0,\"hitches\":2,\"limit_fps\":60,\"large_rendered\":false,\"target_ms\":20.8,\"full_ms\":40,\"held_by\":\"gpu\",\"frames_end\":" + end
            + ",\"frames_ms\":[" + String.Join(",",frames.Select(f => f.ToString("0.0",CultureInfo.InvariantCulture))) + "],\"cpu\":{\"ms\":14.5,\"load_percent\":38,\"busiest_percent\":71},"
            + "\"gpu\":{\"ms\":22.8,\"load_percent\":98,\"temp_c\":64,\"clock_mhz\":2760,\"power_w\":288},"
            + "\"vram\":{\"used_mb\":9600,\"total_mb\":16000,\"level\":\"high\",\"uses\":[{\"name\":\"textures\",\"mb\":5222},{\"name\":\"ray tracing\",\"mb\":1228},{\"mb\":3}]},\"ram\":{\"used_mb\":21000,\"total_mb\":32000,\"own_mb\":12083},"
            + "\"path\":[{\"value\":\"DLSS Performance\",\"name\":\"upscaling\",\"cost\":null},{\"value\":\"75%\",\"name\":\"DLSS 5\",\"cost\":\"3.4 ms\",\"paused\":false},{\"value\":\"paused\",\"name\":\"Indica Flow\",\"cost\":null,\"paused\":true},{\"value\":\"no name\"}],\"extra_frames\":{\"name\":\"Indica Flow\",\"said\":\"Paused: the game is in the background\"},\"foot\":[\"Coroq 1.3.0\",\"Series X\",5],"
            + "\"note\":{\"text\":\"Video memory is full\",\"warning\":true}}}";
    }
    static LiveFigures Figures(string doc) { return LiveFigures.Of(Files.Json.Deserialize<Dictionary<string,object>>(doc)); }

    internal static void Run(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("liveFeed: " + what); };
        var f = Figures(LiveDoc(100000,7,40,Enumerable.Repeat(25.0,40)));
        need(f != null && f.Displayed == 129 && f.Rendered == 43 && f.Generating && f.FrameMs == 23.2 && f.Latency == 47.3 && f.LatencyEstimated && f.Low01 == 24 && f.Longest == 41 && f.Hitches == 2 && f.Limit == 60 && f.Holds == "gpu"
            && f.CpuMs == 14.5 && f.CpuBusiest == 71 && f.GpuClock == 2760 && f.GpuPower == 288,"the figures");
        need(f.VramLevel == "high" && f.Uses.Count == 2 && f.Uses[0].Name == "textures" && f.RamOwn == 12083 && f.Path.Count == 3 && f.Path[0].Value == "DLSS Performance" && f.Path[0].Name == "upscaling" && f.Path[0].Cost == null && f.Path[1].Cost == "3.4 ms" && !f.Path[0].Paused && !f.Path[1].Paused && f.Path[2].Paused && f.Path[2].Value == "paused" && f.ExtraName == "Indica Flow" && f.ExtraSaid == "Paused: the game is in the background"
            && f.Note == "Video memory is full" && f.NoteWarns && f.Foot.SequenceEqual(new[]{ "Coroq 1.3.0", "Series X" }) && f.Frames.Length == 40,"memory, path, note, foot");
        var runs = Figures(LiveDoc(100000,7,40,Enumerable.Repeat(25.0,40)).Replace("\"said\":\"Paused: the game is in the background\"","\"said\":null"));
        need(runs.ExtraName == "Indica Flow" && runs.ExtraSaid == null,"Indica Flow runs: nothing to say, its line keeps its place");
        foreach (string code in Locale.Codes) { string own = GameMenu.Text(code,"panel.own_ram"); need(own != null && own.Contains(ProductNames.Product) && own.Length > 9,"what the game's part of the RAM is called: " + code); }
        need(f.Hero == 129 && Math.Abs(f.Low(f.Low1).Value - 93) < 0.01,"the lows in the units of the large figure: " + f.Low(f.Low1));
        f.LargeRendered = true;
        need(f.Hero == 43 && f.Low(f.Low1) == 31,"the rendered rate chosen for the large figure");
        f.LargeRendered = false; f.Displayed = null;
        need(!f.Generating && f.Hero == 43 && f.Low(f.Low1) == 31,"no generation: one rate");
        f.Displayed = 129;
        need(Figures("{\"format\":\"coroq-live\",\"at_ms\":5,\"pid\":7,\"fps\":43}") == null && Figures("{\"format\":\"other\",\"at_ms\":5,\"pid\":7,\"panel\":{}}") == null && LiveFigures.Of(null) == null,"nothing without the panel's figures");
        var odd = Figures("{\"format\":\"coroq-live\",\"at_ms\":5,\"pid\":7,\"panel\":{\"rendered_fps\":\"x\",\"frame_ms\":-3,\"latency_ms\":0,\"latency_estimated\":1,\"cpu\":4,\"gpu\":{\"load_percent\":\"9\"},\"path\":{\"value\":1},\"foot\":[\"a\\u0007b\",\" \"],"
            + "\"frames_ms\":[1,\"x\",-2,0,3],\"held_by\":\"vram\",\"vram\":{\"uses\":{},\"level\":\"odd\"},\"note\":7,\"extra_frames\":\"x\"}}");
        need(odd != null && !odd.Rendered.HasValue && !odd.FrameMs.HasValue && !odd.Latency.HasValue && !odd.LatencyEstimated && !odd.GpuLoad.HasValue && odd.Path.Count == 0 && odd.Foot.Length == 0 && odd.Frames.SequenceEqual(new[]{ 1.0, 3.0 })
            && odd.Holds == null && odd.VramLevel == null && odd.Uses.Count == 0 && odd.Note == null && odd.ExtraName == null && odd.ExtraSaid == null && !odd.Generating && !odd.Hero.HasValue,"what does not read is left out");

        var feed = new LiveFeed();
        need(feed.Take(f) && !feed.Take(f) && feed.Frames.Count == 40 && Math.Abs(feed.Frames[39].End - 100000) < 0.01,"a first second; the same one twice is one");
        need(feed.Take(Figures(LiveDoc(101010,7,80,Enumerable.Repeat(25.0,60)))) && feed.Frames.Count == 80 && Math.Abs(feed.Frames[40].End - 100025) < 0.01,"only the new frames, end to end");
        need(feed.Take(Figures(LiveDoc(105000,7,260,Enumerable.Repeat(25.0,60)))) && feed.Frames.Count == 140 && Math.Abs(feed.Frames[139].End - 105000) < 0.01 && Math.Abs(feed.Frames[80].End - 103525) < 0.01,"writes missed: a gap, not a wrong place");
        var line = feed.Columns(105000,5000,100,50);
        need(line.Length == 100 && line[99] == 25 && line[70] == 25 && Double.IsNaN(line[50]) && line[10] == 25,"one value a column, none where nothing was read");
        need(feed.Take(Figures(LiveDoc(106000,7,300,Enumerable.Repeat(20.0,37).Concat(new[]{ 180.0, 40.0, 40.0 })))) && feed.Columns(106000,60000,60,50).Max() == 180,"the worst frame of a column is kept");
        need(feed.Columns(106000,60000,60,200).Max() < 60 && feed.Typical == 25,"nothing above the limit: the mean of the column");
        need(!feed.Take(Figures(LiveDoc(105500,7,300,new double[0]))),"an older write is refused");

        need(feed.Take(Figures(LiveDoc(107000,8,10,Enumerable.Repeat(25.0,10)))) && feed.Frames.Count == 10,"another game start: a new graph");

        var full = new LiveFeed(); long now = 1000000, count = 0;
        for (int s = 0; s < 800; s++) { now += 1000; count += 40; full.Take(Figures(LiveDoc(now,7,count,Enumerable.Repeat(25.0,60)))); }
        need(full.Frames.Count >= 24000 && full.Frames.Count <= 24000 * 1.11 + 40 && Math.Abs(full.Frames[full.Frames.Count - 1].End - now) < 0.01,"ten minutes kept: " + full.Frames.Count);

        string home = Path.Combine(root,"live-home");
        Directory.CreateDirectory(Path.Combine(home,CliExtras.LiveFolder));
        var clock = CliExtras.Clock; var engines = CliInfo.EnginesProbe;
        try {
            var moment = new DateTime(2026,12,21,20,0,0,DateTimeKind.Utc);
            long ms = (long)(moment - new DateTime(1970,1,1,0,0,0,DateTimeKind.Utc)).TotalMilliseconds;
            CliExtras.Clock = () => moment; CliInfo.EnginesProbe = () => new List<int> { 7 };
            var reader = new LiveReader(home);
            need(reader.Read() == null,"no file");
            Action<string,int> write = (text,second) => { File.WriteAllText(CliExtras.LiveFile(home),text); File.SetLastWriteTimeUtc(CliExtras.LiveFile(home),moment.AddSeconds(second)); };
            write(LiveDoc(ms - 400,7,40,new[]{ 25.0 }),0);
            need(reader.Read() != null && reader.Read() == null,"read once for each write");
            write(LiveDoc(ms - 9000,7,40,new[]{ 25.0 }),1);
            need(reader.Read() == null,"too old");
            write("{\"format\":\"coroq-live\",",2);
            need(reader.Read() == null,"cut");
            write(LiveDoc(ms,9,40,new[]{ 25.0 }),3);
            need(reader.Read() == null,"another program's");
            string watch = LiveReader.WatchFile(home);
            reader.Watch();
            need(File.Exists(watch),"the engine is told someone watches");
            File.SetLastWriteTimeUtc(watch,moment.AddDays(-1)); reader.Watch();
            need(File.GetLastWriteTimeUtc(watch) > moment.AddDays(-1),"told again");
            Action<int,int,string> silence = (at,second,panel) => {
                CliExtras.Clock = () => moment.AddMilliseconds(at);
                write("{\"format\":\"coroq-live\",\"at_ms\":" + (ms + at) + ",\"pid\":7,\"fps\":43" + panel + "}",second);
            };
            silence(1000,4,""); need(reader.Read() == null && !reader.Silent,"an engine just asked is given time to answer");
            silence(12000,5,""); need(reader.Read() == null && reader.Silent,"one that writes its file without the panel is said to be silent");
            silence(13000,6,",\"panel\":{\"rendered_fps\":43}"); need(reader.Read() != null && !reader.Silent,"no longer once it answers");
            CliExtras.Clock = () => moment;
            reader.Leave(); reader.Leave();
            need(!File.Exists(watch),"and when it stops");
            need(EngineWindow.Hides(0,0,2560,1440,200,100,1400,900) && EngineWindow.Hides(-8,-8,1928,1048,0,0,1936,1056) && !EngineWindow.Hides(0,0,1920,1080,1800,100,3000,900) && !EngineWindow.Hides(300,200,1000,700,200,100,1400,900),
                "a window wholly behind the game is not drawn");
        } finally { CliExtras.Clock = clock; CliInfo.EnginesProbe = engines; }
        Console.WriteLine("liveFeed: figures read, frames joined without a double or a hole, ten minutes kept, stale and foreign files refused");
    }
}
}
