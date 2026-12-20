// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Text;

namespace Coroq {
internal static class StrictJson {
    internal const int MostDepth = 16;

    internal static bool IsObject(string text) {
        if (text == null) return false;
        int at = 0;
        Space(text,ref at);
        if (at >= text.Length || text[at] != '{' || !Value(text,ref at,0)) return false;
        Space(text,ref at);
        return at == text.Length;
    }
    static void Space(string s,ref int at) {
        while (at < s.Length && (s[at] == ' ' || s[at] == '\t' || s[at] == '\n' || s[at] == '\r')) at++;
    }
    static bool Value(string s,ref int at,int depth) {
        if (at >= s.Length) return false;
        char c = s[at];
        if (c == '{' || c == '[') return Group(s,ref at,depth,c == '{');
        if (c == '"') { string ignored; return Text(s,ref at,out ignored); }
        return Literal(s,ref at,"true") || Literal(s,ref at,"false") || Literal(s,ref at,"null") || Number(s,ref at);
    }
    static bool Group(string s,ref int at,int depth,bool members) {
        if (depth >= MostDepth) return false;
        char close = members ? '}' : ']';
        var names = members ? new HashSet<string>(StringComparer.Ordinal) : null;
        at++;
        Space(s,ref at);
        if (at < s.Length && s[at] == close) { at++; return true; }
        while (true) {
            if (members) {
                string name;
                if (!Text(s,ref at,out name) || name == "__type" || !names.Add(name)) return false;
                Space(s,ref at);
                if (at >= s.Length || s[at] != ':') return false;
                at++;
                Space(s,ref at);
            }
            if (!Value(s,ref at,depth + 1)) return false;
            Space(s,ref at);
            if (at >= s.Length) return false;
            if (s[at] == close) { at++; return true; }
            if (s[at] != ',') return false;
            at++;
            Space(s,ref at);
        }
    }
    static bool Text(string s,ref int at,out string text) {
        text = null;
        if (at >= s.Length || s[at] != '"') return false;
        var b = new StringBuilder();
        for (at++; at < s.Length; at++) {
            char c = s[at];
            if (c == '"') { at++; text = b.ToString(); return true; }
            if (c < ' ') return false;
            if (c != '\\') { b.Append(c); continue; }
            if (++at >= s.Length) return false;
            switch (s[at]) {
                case '"': b.Append('"'); break;
                case '\\': b.Append('\\'); break;
                case '/': b.Append('/'); break;
                case 'b': b.Append('\b'); break;
                case 'f': b.Append('\f'); break;
                case 'n': b.Append('\n'); break;
                case 'r': b.Append('\r'); break;
                case 't': b.Append('\t'); break;
                case 'u': {
                    int code;
                    if (at + 4 >= s.Length || !Int32.TryParse(s.Substring(at + 1,4),NumberStyles.AllowHexSpecifier,CultureInfo.InvariantCulture,out code)) return false;
                    b.Append((char)code);
                    at += 4;
                    break;
                }
                default: return false;
            }
        }
        return false;
    }
    static bool Literal(string s,ref int at,string word) {
        if (at + word.Length > s.Length || String.CompareOrdinal(s,at,word,0,word.Length) != 0) return false;
        at += word.Length;
        return true;
    }
    static bool Number(string s,ref int at) {
        int start = at;
        if (at < s.Length && s[at] == '-') at++;
        if (at < s.Length && s[at] == '0') at++;
        else if (!Digits(s,ref at)) { at = start; return false; }
        if (at < s.Length && s[at] == '.') { at++; if (!Digits(s,ref at)) return false; }
        if (at < s.Length && (s[at] == 'e' || s[at] == 'E')) {
            at++;
            if (at < s.Length && (s[at] == '+' || s[at] == '-')) at++;
            if (!Digits(s,ref at)) return false;
        }
        return true;
    }
    static bool Digits(string s,ref int at) {
        int start = at;
        while (at < s.Length && s[at] >= '0' && s[at] <= '9') at++;
        return at > start;
    }
}
}
