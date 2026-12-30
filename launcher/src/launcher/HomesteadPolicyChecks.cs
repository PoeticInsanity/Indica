// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
// Synthetic checks for the conservative 0.4.0 Homestead policy: no seeding or
// editing, protected user data classification, and manual guidance warnings.
internal static class HomesteadPolicyChecks {
    static void Need(bool ok,string what) {
        if (!ok) throw new InvalidOperationException("homesteadPolicy: " + what);
    }

    internal static void Run(string root) {
        Need(!String.IsNullOrEmpty(root) && Path.IsPathRooted(root),"test root is rooted");
        string parent = Path.Combine(root,"homestead-policy");
        Directory.CreateDirectory(parent);
        string oldFlag = Environment.GetEnvironmentVariable(HomesteadSettingsPolicy.FeatureVariable);
        try {
            using (var fx = new ReliabilityFixture(parent,"case")) {
                string native = Path.Combine(fx.QolStore,"native");
                string homestead = Path.Combine(native,Qol.HomesteadData);
                var protectedFiles = new List<KeyValuePair<string,byte[]>> {
                    new KeyValuePair<string,byte[]>("homestead-settings.tsv",new byte[]{ 0x63,0x6F,0x6E,0x74,0x72,0x6F,0x6C,0x6C,0x65,0x72,0x5F,0x73,0x68,0x6F,0x72,0x74,0x63,0x75,0x74,0x09,0x4F,0x66,0x66,0x0A }),
                    new KeyValuePair<string,byte[]>("Christmas-1.hsp",new byte[]{ 0x43,0x48,0x52,0x49,0x53,0x54,0x4D,0x41,0x53,0x00,0xFF }),
                    new KeyValuePair<string,byte[]>("logs/main.log",new byte[]{ 0x6C,0x6F,0x67,0x0A }),
                    new KeyValuePair<string,byte[]>("layouts/custom-layout.dat",new byte[]{ 1,2,3,4 }),
                    new KeyValuePair<string,byte[]>("owned/owned-vehicles.json",new byte[]{ 0x7B,0x7D }),
                    new KeyValuePair<string,byte[]>("pets/pets.dat",new byte[]{ 9,8,7 }),
                    new KeyValuePair<string,byte[]>("saves/slot1.sav",new byte[]{ 5,5,5,5 }),
                    new KeyValuePair<string,byte[]>("extra-pack/user-pack.bin",new byte[]{ 6,6,6 })
                };
                foreach (var pair in protectedFiles) fx.WriteBytes(Path.Combine(homestead,pair.Key.Replace('/',Path.DirectorySeparatorChar)),pair.Value);
                string before = fx.DigestText(homestead);
                fx.WriteBytes(Path.Combine(fx.Root,"unrelated.bin"),new byte[]{ 1,2,3 });
                string rootBefore = fx.DigestText(fx.Root);

                Need(!HomesteadSettingsPolicy.SeedingEnabled,"seeding feature flag is explicitly false");
                Need(String.Equals(HomesteadSettingsPolicy.FeatureVariable,"COROQ_HOMESTEAD_SETTINGS_SEED",StringComparison.Ordinal),
                    "feature variable is documented");
                foreach (var pair in protectedFiles) {
                    if (pair.Key == "extra-pack/user-pack.bin") continue;
                    Need(HomesteadSettingsPolicy.IsProtectedUserFile("Homestead/" + pair.Key),"protected user file: " + pair.Key);
                }
                Need(HomesteadSettingsPolicy.IsProtectedUserFile("Christmas-1.hsp"),"Christmas pack basename is protected");
                Need(HomesteadSettingsPolicy.IsProtectedUserFile("homestead-settings.tsv"),"settings basename is protected");
                Need(!HomesteadSettingsPolicy.IsProtectedUserFile("Homestead/README.md")
                    && !HomesteadSettingsPolicy.IsProtectedUserFile("Homestead/data/pack.bin")
                    && !HomesteadSettingsPolicy.IsProtectedUserFile("homestead.dll"),"ordinary release files are not classified as protected user data");

                string[] warnings = HomesteadSettingsPolicy.WarningsFor(Qol.HomesteadId);
                Need(warnings.Contains(HomesteadSettingsPolicy.ControllerShortcutWarning)
                    && warnings.Contains(HomesteadSettingsPolicy.SaveBackupWarning)
                    && warnings.Contains(HomesteadSettingsPolicy.VehicleCollectionWarning),"Homestead has all three non-mutating update warnings");
                Need(HomesteadSettingsPolicy.WarningsFor(Qol.MotelsId).Length == 0,"Motels has no Homestead warnings");
                Need(HomesteadSettingsPolicy.GuidanceText(HomesteadSettingsPolicy.ControllerShortcutWarning).Contains(HomesteadSettingsPolicy.ManualControllerGuidance),
                    "manual guidance names Settings > General > Controller shortcut > Off");
                Need(HomesteadSettingsPolicy.GuidanceText(HomesteadSettingsPolicy.ControllerShortcutWarning).Contains("CapsLock LS+RS"),
                    "manual guidance mentions the Indica shortcut conflict");
                Need(HomesteadSettingsPolicy.GuidanceText(HomesteadSettingsPolicy.SaveBackupWarning).Contains("Back up"),
                    "save backup guidance is present");
                Need(HomesteadSettingsPolicy.GuidanceText(HomesteadSettingsPolicy.VehicleCollectionWarning).Contains("user-data"),
                    "vehicle collection risk warning is present");

                string refusal;
                bool seeded = HomesteadSettingsPolicy.TrySeedIfAbsent(Path.Combine(fx.Root,"absent-native"),"controller_shortcut=Off",out refusal);
                Need(!seeded && refusal == HomesteadSettingsPolicy.SeedRefusal,"seed seam refuses without touching files");
                Need(!Directory.Exists(Path.Combine(fx.Root,"absent-native")),"refused seed does not create a folder");

                Environment.SetEnvironmentVariable(HomesteadSettingsPolicy.FeatureVariable,"1");
                seeded = HomesteadSettingsPolicy.TrySeedIfAbsent(homestead,"controller_shortcut=Off",out refusal);
                Need(!seeded && refusal == HomesteadSettingsPolicy.SeedRefusal && !HomesteadSettingsPolicy.SeedingEnabled,
                    "environment cannot enable unverified Homestead seeding in this slice");
                Need(fx.DigestText(homestead) == before && fx.DigestText(fx.Root) == rootBefore,
                    "existing settings, layouts, logs, records, saves, Christmas pack and extra files stay byte-identical");
                Need(File.Exists(Path.Combine(homestead,"homestead-settings.tsv")) && File.Exists(Path.Combine(homestead,"Christmas-1.hsp")),
                    "existing Homestead files remain present");
            }
        } finally {
            Environment.SetEnvironmentVariable(HomesteadSettingsPolicy.FeatureVariable,oldFlag);
        }
        Console.WriteLine("homesteadPolicy: no seed/edit path, protected files, manual guidance and non-mutating warnings checked");
    }
}
}
