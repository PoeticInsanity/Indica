// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.IO.Pipes;
using System.Text;
using System.Threading;
using System.Threading.Tasks;

namespace Coroq {
internal static class PresenceConfig {
    internal const string AppIdVariable = "INDICA_DISCORD_APP_ID";
    internal const string OfficialAppId = "1445160676522856458";
    internal const string LogoAsset = "indica_logo", SeriesXAsset = "series_x", SeriesSAsset = "series_s";
    internal static string Resolve(string configured) {
        string chosen = Environment.GetEnvironmentVariable(AppIdVariable);
        if (ValidId(chosen)) return chosen;
        return ValidId(configured) ? configured : OfficialAppId;
    }
    internal static string ClientId { get { return Resolve(null); } }
    internal static bool IsOfficial(string id) { return id == OfficialAppId; }
    internal static bool ValidId(string id) {
        if (id == null || id.Length < 17 || id.Length > 20 || id[0] == '0') return false;
        foreach (char c in id) if (c < '0' || c > '9') return false;
        ulong value;
        return UInt64.TryParse(id,System.Globalization.NumberStyles.None,System.Globalization.CultureInfo.InvariantCulture,out value);
    }
    internal static bool Configured { get { return ClientId.Length > 0; } }
    internal static bool GameEnabled { get { return Product.Enabled("COROQ_DISCORD_GAME"); } }
}

/// <summary>One place for the Discord activity payload. The built-in official
/// game app always receives the strictly minimal In game details and timer;
/// assets and an optional state are only for a valid custom app override.</summary>
internal static class DiscordPayload {
    internal static Dictionary<string,object> Start(DateTime started) {
        return new Dictionary<string,object> { {"start",new DateTimeOffset(started.ToUniversalTime()).ToUnixTimeSeconds()} };
    }
    internal static Dictionary<string,object> InGame(string appId,string customState,DateTime started) {
        var activity = new Dictionary<string,object> {
            {"details","In game"},
            {"timestamps",Start(started)}
        };
        if (!String.IsNullOrEmpty(appId) && PresenceConfig.ValidId(appId) && !PresenceConfig.IsOfficial(appId)) {
            activity["assets"] = new Dictionary<string,object> {
                {"large_image",PresenceConfig.LogoAsset},
                {"large_text",ProductNames.Product}
            };
            if (!String.IsNullOrWhiteSpace(customState)) activity["state"] = customState;
        }
        return activity;
    }
}

internal sealed class DiscordPresence {
    readonly string clientId, pipePrefix;
    readonly object gate = new object();
    readonly AutoResetEvent wake = new AutoResetEvent(false);
    Dictionary<string,object> wanted;
    bool dirty, stopping;
    volatile bool muted;
    readonly Thread worker;

    internal DiscordPresence(string clientId,string pipePrefix) {
        this.clientId = clientId;
        this.pipePrefix = pipePrefix;
        worker = new Thread(Run) { IsBackground = true, Name = "Discord presence" };
        worker.Start();
    }
    internal void Show(Dictionary<string,object> activity) {
        lock (gate) { wanted = activity; dirty = true; }
        wake.Set();
    }
    internal void Stop(bool clear) {
        lock (gate) { wanted = null; muted = !clear; dirty = clear; stopping = true; }
        wake.Set();
        worker.Join(1500);
    }

    void Run() {
        NamedPipeClientStream pipe = null;
        DateTime nextTry = DateTime.MinValue;
        while (true) {
            bool stop;
            lock (gate) stop = stopping;
            try {
                if (pipe != null && !pipe.IsConnected) { pipe.Dispose(); pipe = null; }
                if (pipe == null && !stop && DateTime.UtcNow >= nextTry) {
                    nextTry = DateTime.UtcNow.AddSeconds(30);
                    pipe = Connect();
                    if (pipe != null) lock (gate) dirty = wanted != null || stopping;
                }
                Dictionary<string,object> send = null; bool now;
                lock (gate) { now = dirty; send = wanted; dirty = false; }
                if (pipe != null && now) {
                    string json = Files.Json.Serialize(new Dictionary<string,object> {
                        {"cmd","SET_ACTIVITY"}, {"nonce",Guid.NewGuid().ToString()},
                        {"args",new Dictionary<string,object> { {"pid",Process.GetCurrentProcess().Id}, {"activity",send} }} });
                    if (Write(pipe,1,json,send)) Read(pipe,2000);
                }
            } catch (Exception e) {
                if (!(e is IOException || e is TimeoutException || e is ObjectDisposedException || e is InvalidOperationException ||
                      e is UnauthorizedAccessException || e is AggregateException || e is ArgumentException)) throw;
                if (pipe != null) { try { pipe.Dispose(); } catch (IOException) {} pipe = null; }
                lock (gate) dirty = true;
            }
            if (stop) break;
            wake.WaitOne(pipe == null ? 30000 : 15000);
        }
        if (pipe != null) {
            try { Write(pipe,2,"{}"); } catch (Exception e) { if (!(e is IOException || e is ObjectDisposedException || e is InvalidOperationException || e is AggregateException)) throw; }
            pipe.Dispose();
        }
    }
    NamedPipeClientStream Connect() {
        for (int i = 0; i < 10 && !muted; i++) {
            var pipe = new NamedPipeClientStream(".",pipePrefix + i,PipeDirection.InOut,PipeOptions.Asynchronous);
            try {
                pipe.Connect(150);
                if (!Write(pipe,0,Files.Json.Serialize(new Dictionary<string,object> { {"v",1}, {"client_id",clientId} }))) {
                    pipe.Dispose();
                    return null;
                }
                string reply = Read(pipe,3000);
                if (reply != null && reply.Contains("READY")) return pipe;
            } catch (Exception e) {
                if (!(e is IOException || e is TimeoutException || e is UnauthorizedAccessException || e is InvalidOperationException ||
                      e is ObjectDisposedException || e is AggregateException)) throw;
            }
            pipe.Dispose();
        }
        return null;
    }
    bool Write(Stream pipe,int op,string json,Dictionary<string,object> activity = null) {
        byte[] body = Encoding.UTF8.GetBytes(json);
        byte[] frame = new byte[8 + body.Length];
        BitConverter.GetBytes(op).CopyTo(frame,0);
        BitConverter.GetBytes(body.Length).CopyTo(frame,4);
        body.CopyTo(frame,8);
        Task write;
        lock (gate) {
            if (muted || (op == 1 && wanted != activity)) return false;
            write = pipe.WriteAsync(frame,0,frame.Length);
        }
        if (!write.Wait(2000)) throw new TimeoutException();
        pipe.Flush();
        return true;
    }
    static string Read(Stream pipe,int ms) {
        byte[] head = Exactly(pipe,8,ms);
        int length = BitConverter.ToInt32(head,4);
        if (length < 0 || length > 1 << 20) throw new IOException("frame too long");
        return Encoding.UTF8.GetString(Exactly(pipe,length,ms));
    }
    static byte[] Exactly(Stream pipe,int count,int ms) {
        var data = new byte[count];
        int got = 0;
        var until = DateTime.UtcNow.AddMilliseconds(ms);
        while (got < count) {
            int left = (int)Math.Max(1,(until - DateTime.UtcNow).TotalMilliseconds);
            Task<int> read = pipe.ReadAsync(data,got,count - got);
            if (!read.Wait(left)) throw new TimeoutException();
            if (read.Result == 0) throw new IOException("pipe closed");
            got += read.Result;
        }
        return data;
    }
}
}
