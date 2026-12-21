#if COROQ_PC_BIND
using System;
using System.IO;

namespace Coroq {
internal static class DeliveryStageChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("deliveryStage: " + what); }
    internal static void Run(string home) {
        Directory.CreateDirectory(home);
        string file = Path.Combine(home,"image.bin");
        string claim = Pub46Checks.Claim('a',Product.Version);
        File.WriteAllText(file,"COROQ-BUILD-PQ1[" + claim.PadRight(TesterField.Size) + "]CQ-END");
        Need(TesterBuild.Prepared(file,"payload",claim,p => "A"),"prepared image");
        Need(!TesterBuild.Prepared(file,"payload",claim,p => p == file ? "B" : "A"),"different publisher accepted");
        Need(!TesterBuild.Prepared(file,"payload",claim,p => null),"missing publisher accepted");
        Need(!TesterBuild.Prepared(file,"payload",claim.Replace("aaa","bbb"),p => "A"),"wrong prepared manifest");
        Console.WriteLine("deliveryStage: a staged image taken with its manifest and publisher, refused otherwise");
    }
}
}
#endif
