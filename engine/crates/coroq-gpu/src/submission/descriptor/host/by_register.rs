// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(test)]
thread_local! {
    pub(crate) static NOTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) fn noted() -> bool {
    #[cfg(test)]
    if NOTED.get() {
        return true;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_REGISTER_SLOTS_UNNOTED").is_some_and(|v| v == "0");
        tracing::info!(
            on = !on,
            "view heap: the shift and the address of a view shaders only reach through a register are {} \
             (COROQ_REGISTER_SLOTS_UNNOTED{})",
            if on { "written to the heap's tables too" } else { "left out of the heap's tables, which are read by a slot's number" },
            if on { "=0" } else { "=0: written too, as before" }
        );
        on
    })
}
