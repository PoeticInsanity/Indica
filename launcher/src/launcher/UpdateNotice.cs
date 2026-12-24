// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Windows.Threading;

namespace Coroq {
internal sealed partial class Shell {
    bool updated;
    internal string updatedShaders;

    bool Settled { get { return !playing && !working && launchAfterWarm == null && afterEnding == null && overlay.Children.Count == 0; } }

    void ShowWhatsNew(bool atStart) {
        if (atStart) { Dispatcher.BeginInvoke(new Action(delegate { Guard(delegate { ShowWhatsNew(false); }); }),DispatcherPriority.ContextIdle); return; }
        if (NewsCard() || !updated) return;
        Toast(T("updatedTitle",Product.DisplayVersion),updatedShaders ?? T("updatedBody"),"success",Btn(T("news"),delegate { Go("news"); },"Button"));
    }
}
}
