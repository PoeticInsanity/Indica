// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Linq;

namespace Coroq {
internal static class UpdateShaders {
    internal static bool Rebuild(string version,string keyNow,string cache) {
        try {
            var update = UpdateStore.Current.Ready("v" + version);
            string next = update == null || update.installer != null ? null : Product.CacheKeyIn(update.staged);
            return next != null && keyNow != null && next != keyNow && !CacheKeeper.Generations(cache).Any(kept => CacheKeeper.Recorded(kept) == next);
        } catch (Exception e) {
            if (!(Diagnostics.Unavailable(e) || e is ArgumentException || e is InvalidOperationException)) throw;
            return false;
        }
    }
}

internal sealed partial class Shell {
    string updateShadersOf;
    bool updateRebuilds;

    ShaderState ShadersAfterUpdate(GameEntry g) {
        if (feedReady == null || !g.preload || !Product.PreloadAllowed) return null;
        if (!demo && updateShadersOf != feedReady) {
            updateRebuilds = UpdateShaders.Rebuild(feedReady,CacheKey,prefs.ActiveCache); updateShadersOf = feedReady;
            if (updateRebuilds) ShadersLog("Update: Coroq " + feedReady + " has another shader cache key, the shaders are prepared again after it");
        }
        if (!updateRebuilds) return null;
        var after = Files.Json.Deserialize<GameEntry>(Files.Json.Serialize(g));
        Outdate(after,"engine");
        var s = ShadersOf(after);
        return s.Phase == ShaderPhase.Unavailable ? null : s;
    }
    internal string UpdateShaderLine(GameEntry g) {
        var s = ShadersAfterUpdate(g);
        return s == null || !s.UntilPlay.Known ? null : T("shadersAfterUpdate",ShaderTimeBare(s.UntilPlay));
    }
    internal string UpdateAgainText() {
        var s = prefs.library.Select(ShadersAfterUpdate).FirstOrDefault(x => x != null && x.UntilPlay.Known);
        return s == null ? null : T("updateReadyShaders",ShaderTimeText(s.UntilPlay));
    }
    internal string UpdateReadyText() {
        string again = UpdateAgainText();
        return T("updateReadyBody") + (again == null ? "" : " " + again);
    }
}
}
