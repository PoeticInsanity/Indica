// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;

namespace Coroq {
internal static class AtomicWriteChecks {
    internal static void Run(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("atomicWrite: " + what); };
        string folder = Path.Combine(root,"atomic"); Directory.CreateDirectory(folder);
        string file = Path.Combine(folder,"settings");
        Func<int> leftovers = () => Directory.GetFiles(folder).Count(f => Path.GetFileName(f).StartsWith(".indica-",StringComparison.Ordinal));
        var replace = Files.ReplaceStep;
        int fallbacks = Files.Fallbacks;
        try {
            Files.WriteAtomic(file,"{\"v\":1}");
            need(File.ReadAllText(file) == "{\"v\":1}" && leftovers() == 0,"a first write creates the file");
            Files.WriteAtomic(file,"{\"v\":2}");
            need(File.ReadAllText(file) == "{\"v\":2}" && leftovers() == 0,"a second write replaces it");

            var held = new ManualResetEventSlim(false);
            var holder = Task.Run(() => {
                using (new FileStream(file,FileMode.Open,FileAccess.Read,FileShare.Read)) { held.Set(); Thread.Sleep(120); }
            });
            held.Wait();
            Files.WriteAtomic(file,"{\"v\":3}");
            holder.Wait();
            need(File.ReadAllText(file) == "{\"v\":3}" && leftovers() == 0 && Files.Fallbacks == fallbacks,"a file held for a moment is replaced once let go");

            int gone = 0, looks = 0;
            var over = new ManualResetEventSlim(false);
            var looking = Task.Run(() => { while (!over.IsSet) { looks++; if (!File.Exists(file)) gone++; } });
            for (int i = 0; i < 200; i++) Files.WriteAtomic(file,"{\"v\":3,\"n\":" + i + "}");
            over.Set(); looking.Wait();
            need(looks > 200 && gone == 0,"another program never finds the file missing while it is written (" + gone + " times of " + looks + ")");

            string next = Path.Combine(folder,"next");
            File.WriteAllText(next,"{\"v\":3}"); held.Reset(); gone = 0;
            holder = Task.Run(() => {
                using (new FileStream(next,FileMode.Open,FileAccess.Read,FileShare.Read)) {
                    held.Set();
                    for (int i = 0; i < 12; i++) { Thread.Sleep(10); if (!File.Exists(file)) gone++; }
                }
            });
            held.Wait();
            Files.Publish(next,file);
            holder.Wait();
            need(gone == 0 && File.ReadAllText(file) == "{\"v\":3}" && !File.Exists(next),"the new copy held by another program: the old one stays until it is let go");

            File.SetAttributes(file,FileAttributes.ReadOnly);
            bool kept = false;
            try { Files.WriteAtomic(file,"{\"v\":0}"); } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException)) throw; kept = true; }
            File.SetAttributes(file,FileAttributes.Normal);
            need(kept && File.ReadAllText(file) == "{\"v\":3}" && leftovers() == 0,"a read-only file is left as it is, and the writer is told");
            fallbacks = Files.Fallbacks;

            int tries = 0;
            Files.ReplaceStep = delegate { tries++; throw new IOException("Unable to remove the file to be replaced.",unchecked((int)0x80070497)); };
            Files.WriteAtomic(file,"{\"v\":4}");
            need(File.ReadAllText(file) == "{\"v\":4}" && leftovers() == 0,"a replace that keeps failing falls back to a plain move");
            need(tries == 6 && Files.Fallbacks == fallbacks + 1,"five short waits before the fallback (" + tries + " tries)");

            Files.WriteAtomic(file,"{\"v\":5}","{\"v\":4}");
            need(File.ReadAllText(file) == "{\"v\":5}" && leftovers() == 0,"the checked write takes the same way");
            bool refused = false;
            try { Files.WriteAtomic(file,"{\"v\":6}","{\"v\":4}"); } catch (IOException) { refused = true; }
            need(refused && File.ReadAllText(file) == "{\"v\":5}" && leftovers() == 0,"the checked write refuses a file that moved");
            Files.ReplaceStep = replace;

            string home = Path.Combine(root,"atomic-home"); Directory.CreateDirectory(home);
            var prefs = new Preferences { data = Path.Combine(root,"data"), cache = Path.Combine(root,"cache") };
            prefs.Write(home);
            prefs.theme = "dark"; prefs.Write(home);
            need(Preferences.Load(home).theme == "dark","the launcher's settings written twice read back");
        } finally { Files.ReplaceStep = replace; }
        Console.WriteLine("atomicWrite: settings written whole, a held file replaced once let go, after five short waits a plain move instead of a replace, the checked write refusing a moved file, no temporary file left");
    }
}
}
