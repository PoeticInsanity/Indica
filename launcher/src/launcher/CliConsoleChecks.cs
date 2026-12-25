// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using Microsoft.Win32.SafeHandles;

namespace Coroq {
internal static class CliConsoleChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("cliConsole: " + what); }

    static readonly string[] Variables = {"COROQ_PROFILE_DIR","COROQ_TEST_HEADLESS","NO_COLOR","COROQ_LANGUAGE"};

    internal static void Run(string root) {
        string cli = Path.Combine(Product.Base,"coroq-cli.exe");
        Need(File.Exists(cli) && File.Exists(Path.Combine(Product.Base,ProductNames.Desktop)),"coroq-cli.exe beside " + ProductNames.Desktop + " in " + Product.Base);
        var saved = Variables.ToDictionary(v => v,v => Environment.GetEnvironmentVariable(v));
        try {
            Environment.SetEnvironmentVariable("COROQ_PROFILE_DIR",Directory.CreateDirectory(Path.Combine(root,"profile")).FullName);
            Environment.SetEnvironmentVariable("COROQ_TEST_HEADLESS","1");
            Environment.SetEnvironmentVariable("NO_COLOR","1");
            Environment.SetEnvironmentVariable("COROQ_LANGUAGE",null);
            string version = ProductNames.Product + " " + Product.Version + " \u00b7 ";
            InConsole(cli,"version",s => s.Exit == Cli.Ok && s.Screen.Contains(version),"version");
            InConsole(cli,"version --json",s => s.Exit == Cli.Ok && s.Screen.Contains("\"command\":\"version\"") && s.Screen.Contains("\"version\":\"" + Product.Version + "\""),"version --json");
            InConsole(cli,"config",s => s.Exit == Cli.Ok && s.Screen.Contains("processor: ") && s.Screen.Contains("memory: "),"config");
            InConsole(cli,"config --nope",s => s.Exit == Cli.Usage && s.Screen.Contains("usage.bad-argument"),"config --nope (stderr and exit 2)");
            string french = Cli.Help("fr","warmup");
            char wide = french.FirstOrDefault(c => c > '\u00ff');
            Need(wide != default(char) && french.Contains("Pr\u00e9pare"),"the warmup help in French holds a character beyond Latin-1");
            InConsole(cli,"help warmup --lang fr",s => s.Exit == Cli.Ok && s.Screen.Contains(wide) && s.Screen.Contains("Pr\u00e9pare"),"help in French (Unicode)");
            using (var t = new Terminal(cli,"profile save console-input --from -",false)) {
                t.Type("x\r");
                t.Type("\u001a\r");
                Need(t.Wait(60000) && t.Exit == Cli.Refused && t.Settled(s => s.IndexOf("not a JSON object",StringComparison.OrdinalIgnoreCase) >= 0),"--from - reads the console: " + t);
            }
            using (var t = new Terminal(cli,"profile save console-break --from -",false)) {
                t.Type("zq");
                Need(t.Until(s => s.Contains("zq"),60000),"the launcher reads the console before Ctrl+C: " + t);
                var desktop = t.Child(ProductNames.Desktop);
                Need(desktop != null,"the launcher under coroq-cli");
                using (desktop) {
                    t.Type("\u0003");
                    Need(t.Wait(15000) && t.Exit != Cli.Ok,"Ctrl+C ends coroq-cli: " + t);
                    Need(desktop.WaitForExit(15000),"Ctrl+C ends the launcher");
                }
            }
            using (var t = new Terminal(cli,"version",true)) {
                Need(t.Wait(60000) && t.Exit == Cli.Ok && t.Piped(s => s.Contains(version)) && !t.Screen.Contains(version),"stdout piped from a console: " + t);
            }
            using (var t = new Terminal(cli,"config --nope",true)) {
                Need(t.Wait(60000) && t.Exit == Cli.Usage && t.Settled(s => s.Contains("usage.bad-argument")) && t.Piped(s => s.Contains(Cli.HelpLine())) && !t.PipedText.Contains("usage.bad-argument"),
                    "stderr on the console, stdout piped: " + t);
            }
            var plain = Redirected(cli,"version",null);
            Need(plain.Exit == Cli.Ok && plain.Out.Contains(version) && plain.Err == "","version redirected: " + plain);
            var json = Redirected(cli,"version --json",null);
            var line = json.Out.Split('\n').Select(l => l.Trim()).Where(l => l.Length > 0).ToList();
            Need(json.Exit == Cli.Ok && line.Count == 1,"version --json redirected: " + json);
            var doc = Files.Json.Deserialize<Dictionary<string,object>>(line[0]);
            Need((string)doc["event"] == "result" && (string)doc["command"] == "version" && (string)doc["version"] == Product.Version,"version --json fields: " + line[0]);
            var usage = Redirected(cli,"config --nope",null);
            Need(usage.Exit == Cli.Usage && usage.Err.Contains("usage.bad-argument"),"config --nope redirected: " + usage);
            foreach (string wrong in new[]{ "config --nope --json","config --format json --nope","nosuchcommand --json" }) {
                var said = Redirected(cli,wrong,null);
                var fault = Files.Json.Deserialize<Dictionary<string,object>>(said.Out);
                Need(said.Exit == Cli.Usage && said.Err == "" && (string)fault["event"] == "error" && ((string)fault["error_code"]).StartsWith("usage.",StringComparison.Ordinal),wrong + ": JSON alone: " + said);
            }
            var input = Redirected(cli,"profile save pipe-input --from -","x");
            Need(input.Exit == Cli.Refused && input.Err.IndexOf("not a JSON object",StringComparison.OrdinalIgnoreCase) >= 0,"--from - redirected: " + input);
            Console.WriteLine("cliConsole: forwarded commands print, exit and read the input in a console, piped and redirected; Ctrl+C ends both programs");
            Consents(cli,Path.Combine(Product.Roaming,"Indica"));
        } finally { foreach (var pair in saved) Environment.SetEnvironmentVariable(pair.Key,pair.Value); }
    }

    static void Consents(string cli,string home) {
        foreach (string word in new[]{ "y","Y\r\n"," yes ","YES" }) Need(CliConsent.Granted(word),"\"" + word + "\" allows");
        foreach (string word in new[]{ null,"","\r\n","n","no","yy","o","\u0443" }) Need(!CliConsent.Granted(word),"\"" + word + "\" refuses");
        const string question = "[y/N]";
        string shown = Path.Combine(CliProfiles.Folder(home),"shown.json");
        for (int i = 0; i < 2; i++)
            InConsole(cli,"profile save shown --set upscaler=fsr",s => s.Exit == Cli.Ok && s.Screen.Contains("Saved shown") && !s.Screen.Contains(question) && File.Exists(shown),
                i == 0 ? "a new profile saved without a question" : "the same profile saved again without a question");
        var prefs = Preferences.LoadForReport(home);
        prefs.language = "en"; prefs.Write(home);
        foreach (string answer in new[]{ "\r","no\r" })
            using (var t = new Terminal(cli,"profile save shown --set upscaler=off",false)) {
                Need(t.Until(s => s.Contains(question),60000) && t.Screen.Contains("A command asks to replace a profile") && t.Screen.Contains("Profile: shown") && t.Screen.Contains("upscaler=off"),"the question in the console: " + t);
                t.Type(answer);
                Need(t.Wait(30000) && t.Exit == Cli.Consent && t.Settled(s => s.Contains("The player refused")) && File.ReadAllText(shown).Contains("\"fsr\""),"refused in the console, nothing written: " + t);
            }
        prefs.language = "fr"; prefs.Write(home);
        using (var t = new Terminal(cli,"profile delete shown --json",true)) {
            var words = new Locale("fr");
            Need(t.Until(s => s.Contains(question),60000) && t.Screen.Contains(words.T("agentConsentProfileDeleteCli")) && t.Screen.Contains(words.T("agentConsentTerminal")) && t.PipedText == "","the question on the console alone, in the launcher's language: " + t);
            t.Type("y\r");
            Need(t.Wait(30000) && t.Exit == Cli.Ok && !File.Exists(shown) && t.Piped(s => s.EndsWith("\n",StringComparison.Ordinal)),"allowed in the console: " + t);
            var said = Files.Json.Deserialize<Dictionary<string,object>>(t.PipedText);
            Need((string)said["event"] == "result" && (string)said["status"] == "deleted" && !t.Screen.Contains("\"event\""),"the output is JSON alone: " + t);
        }
        var saved = Redirected(cli,"profile save hidden --set upscaler=fsr",null);
        Need(saved.Exit == Cli.Ok && saved.Err == "","a script saves a new profile without a question: " + saved);
        var refused = Redirected(cli,"profile delete hidden --json",null);
        var error = Files.Json.Deserialize<Dictionary<string,object>>(refused.Out);
        Need(refused.Exit == Cli.Consent && (string)error["reason_id"] == "consent_refused" && refused.Err.Contains("asks on this PC's screen") && File.Exists(Path.Combine(CliProfiles.Folder(home),"hidden.json")),
            "without a console, the question on the screen and said so: " + refused);
        Console.WriteLine("cliConsole: a change typed in a console asked there, in the launcher's language, its output left alone; a new profile asks nothing; without a console, the screen");
    }

    static void InConsole(string cli,string args,Func<Terminal,bool> ok,string what) {
        using (var t = new Terminal(cli,args,false)) {
            Need(t.Wait(60000),what + ": coroq-cli ends");
            Need(t.Settled(s => ok(t)),what + " in a console: " + t);
        }
    }

    sealed class Result {
        internal int Exit; internal string Out, Err;
        public override string ToString() { return "exit " + Exit + ", stdout [" + Out + "], stderr [" + Err + "]"; }
    }

    static Result Redirected(string cli,string args,string input) {
        var start = new ProcessStartInfo(cli,args) {
            UseShellExecute = false, CreateNoWindow = true, RedirectStandardInput = true, RedirectStandardOutput = true, RedirectStandardError = true,
            StandardOutputEncoding = new UTF8Encoding(false), StandardErrorEncoding = new UTF8Encoding(false)
        };
        using (var child = Process.Start(start)) {
            var output = child.StandardOutput.ReadToEndAsync();
            var error = child.StandardError.ReadToEndAsync();
            if (input != null) child.StandardInput.Write(input);
            child.StandardInput.Close();
            Need(child.WaitForExit(60000),args + ": coroq-cli ends");
            return new Result { Exit = child.ExitCode, Out = output.Result.Replace("\r\n","\n"), Err = error.Result.Replace("\r\n","\n") };
        }
    }

    internal sealed class Terminal : IDisposable {
        [StructLayout(LayoutKind.Sequential)] struct Size { public short X, Y; }
        [StructLayout(LayoutKind.Sequential,CharSet = CharSet.Unicode)]
        struct StartupInfo {
            public int cb; public string reserved, desktop, title;
            public int x, y, width, height, columns, rows, fill, flags;
            public short show, extra; public IntPtr extraData, input, output, error;
        }
        [StructLayout(LayoutKind.Sequential)] struct StartupInfoEx { public StartupInfo info; public IntPtr attributes; }
        [StructLayout(LayoutKind.Sequential)] struct ProcessInformation { public IntPtr process, thread; public int id, threadId; }
        [StructLayout(LayoutKind.Sequential,CharSet = CharSet.Unicode)]
        struct Entry {
            public int size, usage, id; public IntPtr heap; public int module, threads, parent, priority, flags;
            [MarshalAs(UnmanagedType.ByValTStr,SizeConst = 260)] public string exe;
        }
        [DllImport("kernel32.dll",SetLastError = true)] static extern bool CreatePipe(out IntPtr read,out IntPtr write,IntPtr attributes,int size);
        [DllImport("kernel32.dll",SetLastError = true)] static extern bool SetHandleInformation(IntPtr handle,int mask,int flags);
        [DllImport("kernel32.dll")] static extern int CreatePseudoConsole(Size size,IntPtr input,IntPtr output,int flags,out IntPtr console);
        [DllImport("kernel32.dll")] static extern void ClosePseudoConsole(IntPtr console);
        [DllImport("kernel32.dll",SetLastError = true)] static extern bool InitializeProcThreadAttributeList(IntPtr list,int count,int flags,ref IntPtr size);
        [DllImport("kernel32.dll",SetLastError = true)] static extern bool UpdateProcThreadAttribute(IntPtr list,int flags,IntPtr attribute,IntPtr value,IntPtr size,IntPtr previous,IntPtr returned);
        [DllImport("kernel32.dll")] static extern void DeleteProcThreadAttributeList(IntPtr list);
        [DllImport("kernel32.dll",SetLastError = true,CharSet = CharSet.Unicode)]
        static extern bool CreateProcessW(string application,StringBuilder command,IntPtr process,IntPtr thread,bool inherit,int flags,IntPtr environment,string directory,ref StartupInfoEx startup,out ProcessInformation information);
        [DllImport("kernel32.dll")] static extern uint WaitForSingleObject(IntPtr handle,uint ms);
        [DllImport("kernel32.dll")] static extern bool GetExitCodeProcess(IntPtr process,out int code);
        [DllImport("kernel32.dll")] static extern bool TerminateProcess(IntPtr process,int code);
        [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
        [DllImport("kernel32.dll",SetLastError = true)] static extern IntPtr CreateToolhelp32Snapshot(int flags,int id);
        [DllImport("kernel32.dll",CharSet = CharSet.Unicode)] static extern bool Process32FirstW(IntPtr snapshot,ref Entry entry);
        [DllImport("kernel32.dll",CharSet = CharSet.Unicode)] static extern bool Process32NextW(IntPtr snapshot,ref Entry entry);

        static readonly Regex Escape = new Regex(@"\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b[()][0-9A-Za-z]|\x1b[=>78]");
        readonly IntPtr console, attributes, process, thread;
        readonly int id;
        readonly FileStream keys;
        readonly MemoryStream screen = new MemoryStream(), piped = new MemoryStream();
        readonly List<Thread> readers = new List<Thread>();
        readonly string args;

        internal Terminal(string exe,string args,bool pipeOut) {
            this.args = args;
            IntPtr inRead, inWrite, outRead, outWrite, pipeRead = IntPtr.Zero, pipeWrite = IntPtr.Zero;
            bool input = CreatePipe(out inRead,out inWrite,IntPtr.Zero,0), output = CreatePipe(out outRead,out outWrite,IntPtr.Zero,0);
            Need(input && output,"pipes for the console");
            int made = CreatePseudoConsole(new Size { X = 400, Y = 100 },inRead,outWrite,0,out console);
            CloseHandle(inRead); CloseHandle(outWrite);
            Need(made == 0,"CreatePseudoConsole " + made);
            keys = new FileStream(new SafeFileHandle(inWrite,true),FileAccess.Write);
            Drain(outRead,screen);
            if (pipeOut) {
                Need(CreatePipe(out pipeRead,out pipeWrite,IntPtr.Zero,0) && SetHandleInformation(pipeWrite,1,1),"the output pipe");
                Drain(pipeRead,piped);
            }
            IntPtr size = IntPtr.Zero;
            int count = pipeOut ? 2 : 1;
            InitializeProcThreadAttributeList(IntPtr.Zero,count,0,ref size);
            attributes = Marshal.AllocHGlobal(size);
            IntPtr handles = Marshal.AllocHGlobal(IntPtr.Size);
            try {
                Need(InitializeProcThreadAttributeList(attributes,count,0,ref size),"the attribute list");
                Need(UpdateProcThreadAttribute(attributes,0,(IntPtr)0x00020016,console,(IntPtr)IntPtr.Size,IntPtr.Zero,IntPtr.Zero),"the pseudoconsole attribute");
                if (pipeOut) {
                    Marshal.WriteIntPtr(handles,pipeWrite);
                    Need(UpdateProcThreadAttribute(attributes,0,(IntPtr)0x00020002,handles,(IntPtr)IntPtr.Size,IntPtr.Zero,IntPtr.Zero),"the handle list");
                }
                var startup = new StartupInfoEx { attributes = attributes };
                startup.info.cb = Marshal.SizeOf(typeof(StartupInfoEx));
                startup.info.flags = 0x100;
                startup.info.output = pipeWrite;
                ProcessInformation started;
                Need(CreateProcessW(exe,new StringBuilder("\"" + exe + "\" " + args),IntPtr.Zero,IntPtr.Zero,pipeOut,0x00080000,IntPtr.Zero,Product.Base,ref startup,out started),
                    "CreateProcess " + Marshal.GetLastWin32Error());
                process = started.process; thread = started.thread; id = started.id;
            } finally {
                Marshal.FreeHGlobal(handles);
                if (pipeWrite != IntPtr.Zero) CloseHandle(pipeWrite);
            }
        }

        void Drain(IntPtr handle,MemoryStream into) {
            var reader = new Thread(() => {
                using (var stream = new FileStream(new SafeFileHandle(handle,true),FileAccess.Read)) {
                    var buffer = new byte[4096];
                    try { for (int n; (n = stream.Read(buffer,0,buffer.Length)) > 0;) lock (into) into.Write(buffer,0,n); } catch (IOException) {}
                }
            }) { IsBackground = true };
            reader.Start();
            readers.Add(reader);
        }

        static string Text(MemoryStream bytes) { lock (bytes) return Encoding.UTF8.GetString(bytes.ToArray()); }
        internal string Output { get { return Text(screen); } }
        internal string Screen { get { return Escape.Replace(Output,""); } }
        internal string PipedText { get { return Text(piped); } }

        internal void Type(string text) {
            byte[] bytes = Encoding.UTF8.GetBytes(text);
            keys.Write(bytes,0,bytes.Length);
            keys.Flush();
            Thread.Sleep(100);
        }
        internal bool Wait(int ms) { return WaitForSingleObject(process,(uint)ms) == 0; }
        internal int Exit { get { int code; GetExitCodeProcess(process,out code); return code; } }
        internal bool Until(Func<string,bool> seen,int ms) {
            var until = DateTime.UtcNow.AddMilliseconds(ms);
            while (!seen(Screen)) {
                if (DateTime.UtcNow > until) return false;
                Thread.Sleep(50);
            }
            return true;
        }
        internal bool Settled(Func<string,bool> seen) { return Until(seen,10000); }
        internal bool Piped(Func<string,bool> seen) {
            for (int i = 0; i < 200; i++) { if (seen(PipedText)) return true; Thread.Sleep(50); }
            return false;
        }

        internal Process Child(string name) {
            IntPtr snapshot = CreateToolhelp32Snapshot(2,0);
            if (snapshot == IntPtr.Zero || snapshot == new IntPtr(-1)) return null;
            try {
                var e = new Entry { size = Marshal.SizeOf(typeof(Entry)) };
                for (bool more = Process32FirstW(snapshot,ref e); more; more = Process32NextW(snapshot,ref e)) {
                    if (e.parent != id || !String.Equals(e.exe,name,StringComparison.OrdinalIgnoreCase)) continue;
                    try { return Process.GetProcessById(e.id); } catch (ArgumentException) { return null; }
                }
            } finally { CloseHandle(snapshot); }
            return null;
        }

        public override string ToString() {
            return args + " (" + (Wait(0) ? "exit 0x" + Exit.ToString("X") : "running") + ") screen [" + Screen.Trim() + "]" + (piped.Length > 0 ? " piped [" + PipedText.Trim() + "]" : "");
        }

        public void Dispose() {
            ClosePseudoConsole(console);
            if (!Wait(10000)) TerminateProcess(process,1);
            foreach (var reader in readers) reader.Join(10000);
            keys.Dispose();
            DeleteProcThreadAttributeList(attributes);
            Marshal.FreeHGlobal(attributes);
            CloseHandle(process); CloseHandle(thread);
        }
    }
}
}
