use super::*;
use std::ptr::NonNull;

struct FileRef(NonNull<Instance<File>>);

impl Drop for FileRef {
    fn drop(&mut self) {
        release(self.0.as_ptr());
    }
}

fn hold_files() -> bool {
    static HOLD: OnceLock<bool> = OnceLock::new();
    *HOLD.get_or_init(|| on_unless_zero(std::env::var_os("COROQ_DS_FILE_HOLD").as_deref()))
}

pub(super) struct QueuedRead {
    pub(super) request: Request,
    into: Option<Destination>,
    _file: Option<FileRef>,
}

impl QueuedRead {
    pub(super) fn new(request: Request) -> Self {
        let into = request
            .written_range()
            .map(|(at, len)| coroq_gpu::textures::mips::destination(at, len));
        let file = if request.options & !(OPT_ZLIB | OPT_BCPACK) == 0 && hold_files() {
            NonNull::new(request.source.cast_mut().cast::<Instance<File>>()).map(|file| {
                add_object_ref(file.as_ptr());
                FileRef(file)
            })
        } else {
            None
        };
        Self {
            request,
            into,
            _file: file,
        }
    }

    pub(super) fn unrun(mut self) -> Option<Destination> {
        self.into.take()
    }

    pub(super) fn submitted(&mut self, at: std::time::Instant, lower_running: bool) {
        if let Some(Destination::Buffer(hold)) = &mut self.into {
            hold.submitted(at, lower_running);
        }
    }

    #[cfg(test)]
    pub(super) fn fixture(request: Request) -> Self {
        Self {
            request,
            into: None,
            _file: None,
        }
    }

    pub(super) fn run(mut self, queued: SubmitTime, urgent: bool, release_staging: impl FnOnce()) -> Result<(), HRESULT> {
        if let Some(Destination::Buffer(hold)) = &mut self.into {
            hold.started();
        }
        if self.request.options & OPT_MEMORY_SOURCE == 0
            && let Some(delay) = io_delay()
        {
            std::thread::sleep(delay);
        }
        stats::started(queued);
        let running = std::time::Instant::now();
        let foreground = low_io_priority() && read_is_foreground(mip_normal_priority(), urgent, self.into.as_ref());
        READ_FOREGROUND.set(foreground);
        let result = execute(&self.request, self.into.as_ref());
        READ_FOREGROUND.set(false);
        let us = running.elapsed().as_micros() as u64;
        RUN[0].fetch_add(1, Ordering::Relaxed);
        RUN[1].fetch_add(u64::from(self.request.destination_size), Ordering::Relaxed);
        RUN[2].fetch_add(us, Ordering::Relaxed);
        RUN[3].fetch_max(us, Ordering::Relaxed);
        coroq_gpu::diag::hitch::note_timed(coroq_gpu::diag::hitch::Activity::StorageReads, us, u64::from(self.request.destination_size));
        run_line();
        if matches!(self.into, Some(Destination::Buffer(_))) {
            release_staging();
        }
        if let Some(into) = self.into.take() {
            coroq_gpu::textures::mips::landed(into, result.is_ok());
        }
        stats::finished(&self.request, *result.as_ref().unwrap_or(&Served::Failed));
        result.map(drop)
    }
}
