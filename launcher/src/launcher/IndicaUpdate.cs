// Copyright (C) 2026 the Indica contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Text;

namespace Coroq {
internal sealed class IndicaFeedFormatException : Exception {
    internal IndicaFeedFormatException(string message) : base(message) { }
}

internal sealed class SignedFeed {
    internal string Channel, Version, BuildId, Published, Notes, PayloadUrlText, PayloadSha256, Signature;
    internal Uri PayloadUrl;
    internal long PayloadSize;
    internal ReleaseNumber Number;
}

internal static class IndicaUpdate {
    internal const string Product = "Indica";
    internal const string ProductId = "indica";
    internal const string PublicKeyHex = "df891c2727a8a82d8253a4b4d0a961e536be6f2068b2d571a164a3cce1078edd";
    internal const int FeedSchema = 2;
    internal const int MaxFeedBytes = 64 * 1024;
    internal const long MaxPayloadBytes = 4L << 30;
    internal const int MaxVersionMajor = 0;
    internal const string PayloadAsset = "indica-payload.zip";
    internal const string Repository = "https://github.com/PoeticInsanity/Indica";
    internal const string ReleasesUrl = Repository + "/releases";
    internal static readonly string[] Channels = { "stable", "rc" };

    internal static bool IsChannel(string channel) { return channel == "stable" || channel == "rc"; }

    internal static string FeedUrl(string channel) {
        if (channel == "stable") return "https://raw.githubusercontent.com/PoeticInsanity/Indica/indica-update-stable/latest.json";
        if (channel == "rc") return "https://raw.githubusercontent.com/PoeticInsanity/Indica/indica-update-rc/latest.json";
        return null;
    }

    internal static string PayloadUrl(string version) {
        ReleaseNumber number = ReleaseNumber.Parse(version);
        if (number == null || number.ToString() != version) return null;
        return Repository + "/releases/download/v" + version + "/" + PayloadAsset;
    }

    internal static string Display(string version) {
        ReleaseNumber number = ReleaseNumber.Parse(version);
        if (number == null) return version ?? "";
        string core = number.Core.ToString(3);
        if (number.Pre == null) return core;
        if (String.Equals(number.Pre,"alpha",StringComparison.OrdinalIgnoreCase)) return core + " Alpha " + number.PreNumber.ToString(CultureInfo.InvariantCulture);
        return core + " " + number.Pre.ToUpperInvariant() + "." + number.PreNumber.ToString(CultureInfo.InvariantCulture);
    }

    internal static string DefaultChannel(string version) {
        ReleaseNumber number = ReleaseNumber.Parse(version);
        return number != null && number.Pre != null ? "rc" : "stable";
    }

    // Returns the channel a version belongs to, enforcing canonical version text and the Indica 0.x line.
    internal static bool ChannelOf(string version, out string channel, out ReleaseNumber number) {
        channel = null; number = null;
        if (String.IsNullOrEmpty(version) || version.Length > 33) return false;
        number = ReleaseNumber.Parse(version);
        if (number == null || number.ToString() != version || number.Core.Major != MaxVersionMajor) { number = null; return false; }
        if (number.Pre == null) channel = "stable";
        else if ((number.Pre == "rc" || number.Pre == "alpha") && number.PreNumber >= 1) channel = "rc";
        else { number = null; return false; }
        return true;
    }

    internal static bool Accepts(string channel, string version, out ReleaseNumber number) {
        number = null; string own;
        if (!IsChannel(channel) || !ChannelOf(version, out own, out number) || own != channel) { number = null; return false; }
        return true;
    }
    internal static bool Accepts(string channel, string version) {
        ReleaseNumber number;
        return Accepts(channel, version, out number);
    }

    internal static bool IsLowerHex(string text, int length) {
        if (text == null || text.Length != length) return false;
        foreach (char c in text) if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f'))) return false;
        return true;
    }

    internal static bool IsPrintableAscii(string text, int min, int max, bool spaces) {
        if (text == null || text.Length < min || text.Length > max) return false;
        foreach (char c in text) {
            if (c < 0x20 || c > 0x7e) return false;
            if (!spaces && c == ' ') return false;
        }
        return true;
    }

    internal static byte[] HexBytes(string hex) {
        if (hex == null || (hex.Length & 1) != 0) return null;
        var bytes = new byte[hex.Length / 2];
        for (int i = 0; i < bytes.Length; i++) {
            int hi = HexDigit(hex[i * 2]), lo = HexDigit(hex[i * 2 + 1]);
            if (hi < 0 || lo < 0) return null;
            bytes[i] = (byte)((hi << 4) | lo);
        }
        return bytes;
    }
    static int HexDigit(char c) {
        if (c >= '0' && c <= '9') return c - '0';
        if (c >= 'a' && c <= 'f') return c - 'a' + 10;
        return -1;
    }

    // Strict schema-2 feed reader. Parses JSON without duplicate/unknown/missing fields or trailing data,
    // verifies Ed25519 over the complete canonical message, and only then validates semantic fields.
    internal static bool Read(byte[] body, UpdateSource source, string requestedChannel, out SignedFeed feed, out Problem problem, out string why) {
        feed = null; problem = null; why = null;
        FeedFields fields;
        try { fields = FeedJson.Parse(body); }
        catch (IndicaFeedFormatException e) {
            problem = new Problem("updateUntrusted");
            why = "the Indica update feed is malformed (" + e.Message + ")";
            return false;
        }
        if (!IndicaUpdate.IsLowerHex(fields.signature, 128)) {
            problem = new Problem("updateUntrusted");
            why = "the Indica update feed signature is malformed";
            return false;
        }
        byte[] signature = IndicaUpdate.HexBytes(fields.signature);
        byte[] publicKey = source.TestPublicKey();
        byte[] canonical = Encoding.UTF8.GetBytes(fields.Canonical());
        if (!Ed25519.Verify(publicKey, canonical, signature)) {
            problem = new Problem("updateUntrusted");
            why = "the Indica update feed signature is not valid for this build";
            return false;
        }
        if (fields.schema != "2") {
            problem = new Problem("updateUntrusted");
            why = "the Indica update feed has an unsupported schema";
            return false;
        }
        if (!IndicaUpdate.IsChannel(fields.channel) || fields.channel != requestedChannel) {
            problem = new Problem("updateUntrusted");
            why = "the Indica update feed is for a channel this build does not take (" + fields.channel + ")";
            return false;
        }
        ReleaseNumber number;
        if (!IndicaUpdate.Accepts(fields.channel, fields.version, out number)) {
            problem = new Problem("updateUntrusted");
            why = "the Indica update feed offers a version outside the " + fields.channel + " channel or outside the Indica 0.x line (" + fields.version + ")";
            return false;
        }
        if (!IndicaUpdate.IsPrintableAscii(fields.build_id, 1, 128, false)) {
            problem = new Problem("updateUntrusted");
            why = "the Indica update feed has no valid build id";
            return false;
        }
        if (!IsUtcStamp(fields.published)) {
            problem = new Problem("updateUntrusted");
            why = "the Indica update feed has no valid published time";
            return false;
        }
        if (!IndicaUpdate.IsLowerHex(fields.payload_sha256, 64)) {
            problem = new Problem("updateUntrusted");
            why = "the Indica update feed payload SHA-256 is malformed";
            return false;
        }
        long size;
        if (!Int64.TryParse(fields.payload_size, NumberStyles.None, CultureInfo.InvariantCulture, out size) || size <= 0 || size > IndicaUpdate.MaxPayloadBytes) {
            problem = new Problem("updateUntrusted");
            why = "the Indica update feed payload size is out of range";
            return false;
        }
        Uri payloadUri;
        if (!Uri.TryCreate(fields.payload_url, UriKind.Absolute, out payloadUri) || !source.AcceptsPayloadUrl(payloadUri, fields.version)) {
            problem = new Problem("updateUntrusted");
            why = "the Indica update feed payload URL is not an allowed Indica release asset";
            return false;
        }
        if (fields.notes.IndexOf('\0') >= 0) {
            problem = new Problem("updateUntrusted");
            why = "the Indica update feed notes are malformed";
            return false;
        }
        feed = new SignedFeed {
            Channel = fields.channel, Version = fields.version, BuildId = fields.build_id, Published = fields.published, Notes = fields.notes,
            PayloadUrlText = fields.payload_url, PayloadUrl = payloadUri, PayloadSha256 = fields.payload_sha256, PayloadSize = size,
            Signature = fields.signature, Number = number
        };
        return true;
    }

    static bool IsUtcStamp(string text) {
        if (text == null || text.Length != 20) return false;
        DateTime parsed;
        return DateTime.TryParseExact(text,"yyyy-MM-dd'T'HH:mm:ss'Z'",CultureInfo.InvariantCulture,DateTimeStyles.AssumeUniversal | DateTimeStyles.AdjustToUniversal,out parsed);
    }
}

internal sealed class FeedFields {
    internal string schema, channel, version, build_id, published, payload_url, payload_sha256, payload_size, notes, signature;
    internal string Canonical() {
        return "indica-update-v2\n" + schema + "\n" + channel + "\n" + version + "\n" + build_id + "\n" + published + "\n" +
            payload_url + "\n" + payload_sha256 + "\n" + payload_size + "\n" + notes;
    }
}

// Minimal strict JSON reader for the flat schema-2 feed object.
internal sealed class FeedJson {
    const int MaxDepth = 1;
    static readonly string[] Keys = { "schema","channel","version","build_id","published","notes","payload_url","payload_sha256","payload_size","signature" };
    readonly string text;
    int at;

    FeedJson(string text) { this.text = text; }

    internal static FeedFields Parse(byte[] body) {
        if (body == null || body.Length == 0 || body.Length > IndicaUpdate.MaxFeedBytes) throw new IndicaFeedFormatException("empty or too large");
        if (body.Length >= 3 && body[0] == 0xef && body[1] == 0xbb && body[2] == 0xbf) throw new IndicaFeedFormatException("byte order mark");
        string text;
        try { text = new UTF8Encoding(false,true).GetString(body); }
        catch (DecoderFallbackException) { throw new IndicaFeedFormatException("not UTF-8"); }
        var parser = new FeedJson(text);
        var fields = parser.Object();
        parser.Space();
        if (parser.at != text.Length) throw new IndicaFeedFormatException("trailing data");
        if (fields.signature == null) throw new IndicaFeedFormatException("missing fields");
        return fields;
    }

    void Space() {
        while (at < text.Length && (text[at] == ' ' || text[at] == '\t' || text[at] == '\r' || text[at] == '\n')) at++;
    }
    char Peek() { return at < text.Length ? text[at] : '\0'; }
    void Take(char expected) {
        if (at >= text.Length || text[at] != expected) throw new IndicaFeedFormatException("unexpected character");
        at++;
    }
    FeedFields Object() {
        Space();
        Take('{');
        var fields = new FeedFields();
        var seen = new HashSet<string>(StringComparer.Ordinal);
        Space();
        if (Peek() == '}') { Take('}'); throw new IndicaFeedFormatException("missing fields"); }
        while (true) {
            Space();
            if (Peek() != '"') throw new IndicaFeedFormatException("expected field name");
            string key = String();
            if (Array.IndexOf(Keys,key) < 0) throw new IndicaFeedFormatException("unknown field " + key);
            if (!seen.Add(key)) throw new IndicaFeedFormatException("duplicate field " + key);
            Space(); Take(':');
            Space();
            bool integer = key == "schema" || key == "payload_size";
            string value = integer ? Integer() : String();
            switch (key) {
                case "schema": fields.schema = value; break;
                case "channel": fields.channel = value; break;
                case "version": fields.version = value; break;
                case "build_id": fields.build_id = value; break;
                case "published": fields.published = value; break;
                case "notes": fields.notes = value; break;
                case "payload_url": fields.payload_url = value; break;
                case "payload_sha256": fields.payload_sha256 = value; break;
                case "payload_size": fields.payload_size = value; break;
                case "signature": fields.signature = value; break;
            }
            Space();
            if (Peek() == ',') { Take(','); continue; }
            if (Peek() == '}') { Take('}'); break; }
            throw new IndicaFeedFormatException("expected comma or closing brace");
        }
        if (seen.Count != Keys.Length) throw new IndicaFeedFormatException("missing fields");
        return fields;
    }
    string Integer() {
        int start = at;
        if (Peek() == '0') { at++; if (Peek() >= '0' && Peek() <= '9') throw new IndicaFeedFormatException("leading zero"); }
        else if (Peek() >= '1' && Peek() <= '9') { while (Peek() >= '0' && Peek() <= '9') at++; }
        else throw new IndicaFeedFormatException("expected integer");
        if (at - start > 20) throw new IndicaFeedFormatException("integer too long");
        return text.Substring(start, at - start);
    }
    string String() {
        Take('"');
        var result = new StringBuilder();
        while (true) {
            if (at >= text.Length) throw new IndicaFeedFormatException("unterminated string");
            char c = text[at++];
            if (c == '"') break;
            if (c < 0x20) throw new IndicaFeedFormatException("control character in string");
            if (c != '\\') { result.Append(c); continue; }
            if (at >= text.Length) throw new IndicaFeedFormatException("unterminated escape");
            char e = text[at++];
            switch (e) {
                case '"': result.Append('"'); break;
                case '\\': result.Append('\\'); break;
                case '/': result.Append('/'); break;
                case 'b': result.Append('\b'); break;
                case 'f': result.Append('\f'); break;
                case 'n': result.Append('\n'); break;
                case 'r': result.Append('\r'); break;
                case 't': result.Append('\t'); break;
                case 'u':
                    char first = Unicode();
                    if (Char.IsHighSurrogate(first)) {
                        if (at + 2 > text.Length || text[at] != '\\' || text[at + 1] != 'u') throw new IndicaFeedFormatException("unpaired surrogate");
                        at += 2;
                        char second = Unicode();
                        if (!Char.IsLowSurrogate(second)) throw new IndicaFeedFormatException("unpaired surrogate");
                        result.Append(first); result.Append(second);
                    } else if (Char.IsLowSurrogate(first)) throw new IndicaFeedFormatException("unpaired surrogate");
                    else result.Append(first);
                    break;
                default: throw new IndicaFeedFormatException("unknown escape");
            }
        }
        return result.ToString();
    }
    char Unicode() {
        if (at + 4 > text.Length) throw new IndicaFeedFormatException("short unicode escape");
        int value = 0;
        for (int i = 0; i < 4; i++) {
            char c = text[at++];
            int d;
            if (c >= '0' && c <= '9') d = c - '0';
            else if (c >= 'a' && c <= 'f') d = c - 'a' + 10;
            else if (c >= 'A' && c <= 'F') d = c - 'A' + 10;
            else throw new IndicaFeedFormatException("bad unicode escape");
            value = (value << 4) | d;
        }
        return (char)value;
    }
}
}
