use super::*;
use std::ptr::NonNull;

pub(super) struct FileRef(NonNull<Instance<File>>);

unsafe impl Send for FileRef {}

impl FileRef {
    pub(super) fn to(file: NonNull<Instance<File>>) -> Self {
        add_object_ref(file.as_ptr());
        Self(file)
    }

    pub(super) fn file(&self) -> &File {
        &unsafe { self.0.as_ref() }.state
    }
}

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
    file: Option<FileRef>,
    ahead: Option<ahead::Asked>,
}

struct Again {
    request: Request,
    file: FileRef,
}

unsafe impl Send for Again {}
unsafe impl Sync for Again {}

impl Again {
    fn run(self, at: *mut u8) {
        let request = Request {
            destination: at.cast(),
            ..self.request
        };
        let read = QueuedRead {
            request,
            into: destination(&request),
            file: Some(self.file),
            ahead: None,
        };
        let _ = read.run(SubmitTime::now(), false, || ());
    }
}

fn destination(request: &Request) -> Option<Destination> {
    request
        .written_range()
        .map(|(at, len)| coroq_gpu::textures::mips::destination(at, len))
}

impl QueuedRead {
    pub(super) fn new(request: Request) -> Self {
        let file = if request.options & !(OPT_ZLIB | OPT_BCPACK) == 0 && hold_files() {
            NonNull::new(request.source.cast_mut().cast::<Instance<File>>()).map(FileRef::to)
        } else {
            None
        };
        Self {
            request,
            into: destination(&request),
            file,
            ahead: None,
        }
    }

    pub(super) fn place(&mut self, room: impl FnOnce(u64) -> Option<ahead::Asked>) -> Option<ahead::Place> {
        let (file, at, size) = (self.file.as_ref()?, self.request.offset, u64::from(self.request.source_size));
        self.ahead = if size == 0 { None } else { room(size) };
        self.ahead.is_some().then(|| ahead::Place { file: FileRef::to(file.0), at, size })
    }

    pub(super) fn is_for_a_texture(&self) -> bool {
        matches!(&self.into, Some(Destination::Buffer(_)))
    }

    pub(super) fn file_opened(&self) -> u64 {
        self.file.as_ref().map_or(0, |file| file.file().generation)
    }

    fn has_no_memory(&self) -> bool {
        matches!(&self.into, Some(Destination::Buffer(hold)) if hold.has_no_memory())
    }

    fn again(&mut self) -> Option<coroq_gpu::textures::mips::ReadAgain> {
        let Some(Destination::Buffer(_)) = self.into else {
            return None;
        };
        let read = Again {
            request: Request {
                name: std::ptr::null(),
                ..self.request
            },
            file: self.file.take()?,
        };
        Some(Box::new(move |at| read.run(at)))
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
            file: None,
            ahead: None,
        }
    }

    pub(super) fn run(mut self, queued: SubmitTime, urgent: bool, release_staging: impl FnOnce()) -> Result<(), HRESULT> {
        #[cfg(test)]
        crew::at_work(self.request.tag);
        self.ahead = None;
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
        let no_memory = self.has_no_memory();
        let result = if no_memory {
            Err(E_OUTOFMEMORY)
        } else {
            execute(&self.request, self.into.as_ref())
        };
        READ_FOREGROUND.set(false);
        let us = running.elapsed().as_micros() as u64;
        record::ran(us);
        RUN[0].fetch_add(1, Ordering::Relaxed);
        RUN[1].fetch_add(u64::from(self.request.destination_size), Ordering::Relaxed);
        RUN[2].fetch_add(us, Ordering::Relaxed);
        RUN[3].fetch_max(us, Ordering::Relaxed);
        coroq_gpu::diag::hitch::note_timed(coroq_gpu::diag::hitch::Activity::StorageReads, us, u64::from(self.request.destination_size));
        run_line();
        if matches!(self.into, Some(Destination::Buffer(_))) {
            release_staging();
        }
        let again = self.again();
        let later = self
            .into
            .take()
            .is_some_and(|into| coroq_gpu::textures::mips::landed(into, result.map(drop), again));
        stats::finished(&self.request, *result.as_ref().unwrap_or(&Served::Failed));
        if later || no_memory { Ok(()) } else { result.map(drop) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_made_again_brings_its_bytes_elsewhere_and_lets_its_file_go() {
        let path = std::env::temp_dir().join(format!("coroq-read-again-{}", std::process::id()));
        std::fs::write(&path, b"..levels..").unwrap();
        let state = File::new(std::fs::File::open(&path).unwrap(), None);
        let file = Instance::create(Object::new("dstorage file", &FILE_METHODS), state).cast::<Instance<File>>();
        let request = Request {
            options: 0,
            destination: std::ptr::null_mut(),
            _page_offset: 0,
            destination_size: 8,
            source: file.cast(),
            offset: 2,
            source_size: 6,
            intermediate_size: 0,
            tag: 0,
            name: std::ptr::null(),
        };
        let refs = || unsafe { &*file }.refs.load(Ordering::Relaxed);
        for _ in 0..2 {
            add_object_ref(file);
            let again = Again {
                request,
                file: FileRef(NonNull::new(file).unwrap()),
            };
            assert_eq!(refs(), 2);
            let mut out = [0xA5; 8];
            again.run(out.as_mut_ptr());
            assert_eq!(&out, b"levels\xA5\xA5");
            assert_eq!(refs(), 1);
        }
        release(file);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn only_a_read_of_a_mip_buffer_is_kept_to_be_made_again() {
        let mut out = [0u8; 8];
        let request = Request {
            options: 0,
            destination: out.as_mut_ptr().cast(),
            _page_offset: 0,
            destination_size: 8,
            source: std::ptr::null(),
            offset: 0,
            source_size: 8,
            intermediate_size: 0,
            tag: 0,
            name: std::ptr::null(),
        };
        let mut read = QueuedRead::new(request);
        assert!(matches!(read.into, Some(Destination::Title)));
        assert!(!read.has_no_memory() && read.again().is_none());
        assert!(QueuedRead::fixture(request).again().is_none());
    }
}
