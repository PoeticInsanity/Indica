// Test-only stand-in for the Inno Setup backend. Not part of any release build.
// Copied to Indica-Setup.exe or unins000.exe inside a temp profile by run_setup_simulation.py.
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Web.Script.Serialization;

namespace IndicaSetupSim {
internal sealed class Entry {
    public string DisplayName { get; set; }
    public string DisplayVersion { get; set; }
    public string InstallLocation { get; set; }
    public string UninstallString { get; set; }
}

internal static class Program {
    const string Own = "{7E3B2A41-9C5D-4F18-A6E2-3D8B5C1F9A27}_is1";

    static string Value(string[] args,string prefix) {
        string found = null;
        foreach (string a in args)
            if (a.StartsWith(prefix,StringComparison.OrdinalIgnoreCase)) found = a.Substring(prefix.Length).Trim('"');
        return found;
    }
    static bool Flag(string[] args,string flag) {
        return args.Any(a => String.Equals(a,flag,StringComparison.OrdinalIgnoreCase));
    }
    static void Progress(string file,string text) {
        if (!String.IsNullOrEmpty(file)) File.WriteAllText(file,text,new UTF8Encoding(false));
    }
    static void Log(string file,string text) {
        if (String.IsNullOrEmpty(file)) return;
        try { File.AppendAllText(file,text + "\r\n",new UTF8Encoding(false)); } catch (IOException) {} catch (UnauthorizedAccessException) {}
    }
    static void Put(string file,string text) {
        Directory.CreateDirectory(Path.GetDirectoryName(file));
        File.WriteAllText(file,text,new UTF8Encoding(false));
    }
    static List<string> Listed(string folder) {
        var names = new List<string>();
        string file = Path.Combine(folder,"indica-files.json");
        if (!File.Exists(file)) return names;
        try {
            var doc = new JavaScriptSerializer().Deserialize<Dictionary<string,object>>(File.ReadAllText(file,Encoding.UTF8));
            object files;
            if (doc == null || !doc.TryGetValue("files",out files) || files == null) return names;
            var list = files as System.Collections.IEnumerable;
            if (list == null) return names;
            foreach (object item in list) {
                string name = item as string;
                if (String.IsNullOrEmpty(name) || name.Contains("..") || name.Contains(":") || name.Contains("\\") || name.StartsWith("/")) continue;
                names.Add(name.Replace('/','\\'));
            }
        } catch (Exception) {}
        return names;
    }
    static Dictionary<string,Entry> Read(string file) {
        if (!File.Exists(file)) return new Dictionary<string,Entry>(StringComparer.OrdinalIgnoreCase);
        try {
            var read = new JavaScriptSerializer().Deserialize<Dictionary<string,Entry>>(File.ReadAllText(file,Encoding.UTF8));
            return read == null ? new Dictionary<string,Entry>(StringComparer.OrdinalIgnoreCase) : new Dictionary<string,Entry>(read,StringComparer.OrdinalIgnoreCase);
        } catch (Exception) { return new Dictionary<string,Entry>(StringComparer.OrdinalIgnoreCase); }
    }
    static bool IsProduct(string shown) {
        return String.Equals(shown,"Indica",StringComparison.OrdinalIgnoreCase) ||
            (shown ?? "").StartsWith("Indica ",StringComparison.OrdinalIgnoreCase);
    }
    static bool SameFolder(string a,string b) {
        return String.Equals((a ?? "").TrimEnd('\\'),(b ?? "").TrimEnd('\\'),StringComparison.OrdinalIgnoreCase);
    }
    static bool OurEntry(string key,Entry value,string folder) {
        if (value == null) return false;
        if (String.Equals(key,Own,StringComparison.OrdinalIgnoreCase)) return SameFolder(value.InstallLocation,folder);
        if (!IsProduct(value.DisplayName)) return false;
        if (SameFolder(value.InstallLocation,folder)) return true;
        return (value.UninstallString ?? "").IndexOf(folder,StringComparison.OrdinalIgnoreCase) >= 0;
    }
    static void WriteRegistry(string folder,string version,string scope) {
        string dir = Environment.GetEnvironmentVariable("COROQ_SETUP_REGISTRY_DIR");
        if (String.IsNullOrEmpty(dir) || !Path.IsPathRooted(dir)) throw new InvalidOperationException("COROQ_SETUP_REGISTRY_DIR is required");
        string[] files = { "user64.json","user32.json","machine64.json","machine32.json" };
        string placement = null;
        foreach (string name in files) {
            string file = Path.Combine(dir,name);
            var entries = Read(file);
            if (entries.Any(pair => OurEntry(pair.Key,pair.Value,folder))) { placement = file; break; }
        }
        if (placement == null) placement = Path.Combine(dir,scope == "machine" ? "machine64.json" : "user64.json");
        foreach (string name in files) {
            string file = Path.Combine(dir,name);
            var entries = Read(file);
            var dead = entries.Where(pair => OurEntry(pair.Key,pair.Value,folder)).Select(pair => pair.Key).ToList();
            if (dead.Count == 0 && file != placement) continue;
            foreach (string k in dead) entries.Remove(k);
            if (file == placement) {
                entries[Own] = new Entry {
                    DisplayName = "Indica " + version,
                    DisplayVersion = version,
                    InstallLocation = folder,
                    UninstallString = "\"" + Path.Combine(folder,"IndicaSetup.exe") + "\" /uninstall /scope=" + scope + " /target=\"" + folder + "\""
                };
            }
            Directory.CreateDirectory(dir);
            File.WriteAllText(file,new JavaScriptSerializer().Serialize(entries),new UTF8Encoding(false));
        }
    }
    static int Install(string[] args) {
        string folder = Value(args,"/DIR=");
        string progress = Value(args,"/PROGRESS="), log = Value(args,"/LOG=");
        string version = Environment.GetEnvironmentVariable("COROQ_SETUP_SIM_VERSION") ?? "0.3.0 RC.2";
        string mode = Environment.GetEnvironmentVariable("COROQ_SETUP_SIM_MODE") ?? "install";
        if (String.IsNullOrEmpty(folder)) { Log(log,"no /DIR"); return 1; }
        Log(log,"sim backend " + mode + " " + version + " -> " + folder);
        Progress(progress,"prepare 0 1");
        if (mode == "fail") {
            Progress(progress,"copy 0 1");
            Directory.CreateDirectory(Path.Combine(folder,"native"));
            Put(Path.Combine(folder,"Indica.exe"),"BROKEN-PARTIAL launcher");
            Put(Path.Combine(folder,"native","coroq-engine.exe"),"BROKEN-PARTIAL engine");
            Put(Path.Combine(folder,"partial-new.dll"),"partial");
            string list = Path.Combine(folder,"indica-files.json");
            if (File.Exists(list)) File.Delete(list);
            Log(log,"simulated failure after partial copy");
            return 1;
        }
        var previous = Listed(folder);
        Progress(progress,"copy 0 1");
        Directory.CreateDirectory(folder);
        Directory.CreateDirectory(Path.Combine(folder,"native"));
        var current = new List<string> { "Indica.exe","coroq-desktop.exe","native/coroq-engine.exe","IndicaSetup.exe","indica-files.json",".indica-version" };
        Put(Path.Combine(folder,"Indica.exe"),"INDICA-SIM launcher " + version + "\n");
        Put(Path.Combine(folder,"coroq-desktop.exe"),"INDICA-SIM desktop " + version + "\n");
        Put(Path.Combine(folder,"native","coroq-engine.exe"),"INDICA-SIM engine " + version + "\n");
        Put(Path.Combine(folder,"IndicaSetup.exe"),"INDICA-SIM setup front-end " + version + "\n");
        Put(Path.Combine(folder,".indica-version"),version);
        Put(Path.Combine(folder,"indica-files.json"),new JavaScriptSerializer().Serialize(new Dictionary<string,object> { {"format",1},{"files",current} }));
        foreach (string old in previous) {
            string native = old.Replace('/','\\');
            if (current.Contains(old,StringComparer.OrdinalIgnoreCase) || current.Any(c => c.Replace('/','\\').Equals(native,StringComparison.OrdinalIgnoreCase))) continue;
            string victim = Path.Combine(folder,native);
            if (File.Exists(victim)) File.Delete(victim);
        }
        foreach (string marker in Directory.GetFiles(folder,".indica-*")) {
            if (!String.Equals(Path.GetFileName(marker),".indica-version",StringComparison.OrdinalIgnoreCase)) File.Delete(marker);
        }
        Progress(progress,"copy 1 1");
        Progress(progress,"finish 0 1");
        WriteRegistry(folder,version,Flag(args,"/ALLUSERS") ? "machine" : "user");
        Progress(progress,"done 1 1");
        Log(log,"sim install ok");
        return 0;
    }
    static int Uninstall(string[] args) {
        string folder = Value(args,"/DIR=");
        if (String.IsNullOrEmpty(folder)) folder = AppDomain.CurrentDomain.BaseDirectory.TrimEnd('\\');
        string progress = Value(args,"/PROGRESS="), result = Value(args,"/UNINSTALLRESULT=");
        Progress(progress,"uninstall 0 1");
        foreach (string rel in Listed(folder)) {
            string path = Path.Combine(folder,rel);
            try { if (File.Exists(path)) File.Delete(path); } catch (IOException) {} catch (UnauthorizedAccessException) {}
        }
        foreach (string marker in Directory.GetFiles(folder,".indica-*")) {
            try { File.Delete(marker); } catch (IOException) {} catch (UnauthorizedAccessException) {}
        }
        try { if (File.Exists(Path.Combine(folder,"indica-files.json"))) File.Delete(Path.Combine(folder,"indica-files.json")); } catch (IOException) {} catch (UnauthorizedAccessException) {}
        try { Directory.Delete(Path.Combine(folder,"native")); } catch (Exception) {}
        Progress(progress,"done 1 1");
        if (!String.IsNullOrEmpty(result)) Progress(result,"ok\n");
        return 0;
    }
    static int Main(string[] args) {
        string mode = Environment.GetEnvironmentVariable("COROQ_SETUP_SIM_MODE") ?? "install";
        if (mode == "uninstall" || Flag(args,"/UNINSTALLSIM")) return Uninstall(args);
        return Install(args);
    }
}
}
