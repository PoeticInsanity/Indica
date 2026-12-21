#if COROQ_PC_BIND
using System;
using System.Globalization;
using System.Reflection;
using System.Text;

namespace Coroq {
internal static class TesterBuild {
    internal static bool Verify(string claim,string key,string version) {
        if (String.IsNullOrEmpty(claim) || claim.Length > TesterField.Size || !TesterField.Format.IsMatch(claim)) return false;
        string[] fields = claim.Split(':');
        if (fields[4] != version) return false;
        byte[] publicKey = FromHex(key,1984);
        byte[] message = Encoding.ASCII.GetBytes(String.Join(":",fields,0,7));
        return publicKey != null && Hybrid(publicKey,message,FromHex(fields[7],PqNative.Signature));
    }
    static readonly byte[] Domain = Encoding.ASCII.GetBytes("kvupd-pq1\0");
    static bool Hybrid(byte[] key,byte[] payload,byte[] signature) {
        if (key.Length != PqNative.EdPublic + PqNative.MlPublic || signature == null || !PqNative.Available) return false;
        var ed = new byte[PqNative.EdPublic]; var ml = new byte[PqNative.MlPublic];
        Buffer.BlockCopy(key,0,ed,0,ed.Length); Buffer.BlockCopy(key,ed.Length,ml,0,ml.Length);
        var message = new byte[Domain.Length + payload.Length];
        Buffer.BlockCopy(Domain,0,message,0,Domain.Length);
        Buffer.BlockCopy(payload,0,message,Domain.Length,payload.Length);
        return PqNative.Verify(ed,ml,message,signature);
    }
    static byte[] FromHex(string value,int length) {
        if (value == null || value.Length != length * 2) return null;
        var output = new byte[length];
        for (int i = 0; i < length; ++i)
            if (!Byte.TryParse(value.Substring(2*i,2),NumberStyles.AllowHexSpecifier,CultureInfo.InvariantCulture,out output[i])) return null;
        return output;
    }
    internal static bool Prepared(string desktop,string payload,string claim,Func<string,string> signer) {
        if (String.IsNullOrEmpty(claim) || TesterField.Read(desktop) != claim) return false;
        string publisher = signer(payload);
        return !String.IsNullOrEmpty(publisher) && publisher == signer(desktop);
    }
    internal static bool VerifyStage(string payload) {
        try {
            return Load() && Prepared(Assembly.GetExecutingAssembly().Location,payload,
                Environment.GetEnvironmentVariable("COROQ_SETUP_MANIFEST"),Authenticode.Signer);
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            return false;
        }
    }

    internal static bool Load() {
        try {
            string exe = Assembly.GetExecutingAssembly().Location;
            return Verify(TesterField.Read(exe),TesterSecrets.BuildKey,Product.Version);
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            return false;
        }
    }
}
}
#endif
