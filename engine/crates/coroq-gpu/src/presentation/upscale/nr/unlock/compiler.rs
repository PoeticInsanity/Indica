// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::{CStr, CString, c_char, c_void};

const LIBRARY: &str = "nvptxJitCompiler64.dll";
const MOST_SAID: usize = 400;

type Handle = *mut c_void;
type Version = unsafe extern "C" fn(*mut u32, *mut u32) -> i32;
type Create = unsafe extern "C" fn(*mut Handle, usize, *const c_char) -> i32;
type Compile = unsafe extern "C" fn(Handle, i32, *const *const c_char) -> i32;
type Size = unsafe extern "C" fn(Handle, *mut usize) -> i32;
type Fill = unsafe extern "C" fn(Handle, *mut c_char) -> i32;
type Destroy = unsafe extern "C" fn(*mut Handle) -> i32;

pub(in crate::presentation::upscale) struct Compiler {
    create: Create,
    compile: Compile,
    program_size: Size,
    program: Fill,
    log_size: Size,
    log: Fill,
    destroy: Destroy,
    pub(super) version: [u32; 2],
    pub(super) path: String,
}

struct Program<'a> {
    compiler: &'a Compiler,
    handle: Handle,
}

impl Drop for Program<'_> {
    fn drop(&mut self) {
        unsafe { (self.compiler.destroy)(&mut self.handle) };
    }
}

impl Program<'_> {
    fn read(&self, size: Size, fill: Fill) -> Result<Vec<u8>, i32> {
        let mut len = 0;
        let status = unsafe { size(self.handle, &mut len) };
        if status != 0 {
            return Err(status);
        }
        let mut bytes = vec![0u8; len + 1];
        let status = unsafe { fill(self.handle, bytes.as_mut_ptr().cast()) };
        bytes.truncate(len);
        if status == 0 { Ok(bytes) } else { Err(status) }
    }

    fn said(&self) -> String {
        let log = self.read(self.compiler.log_size, self.compiler.log).unwrap_or_default();
        let text = String::from_utf8_lossy(&log);
        text.trim_end_matches('\0').split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MOST_SAID).collect()
    }
}

impl Compiler {
    pub(in crate::presentation::upscale) fn open(folders: &[String]) -> Result<Self, String> {
        use windows_sys::Win32::System::LibraryLoader::{
            GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
        };
        let paths: Vec<String> =
            folders.iter().map(|folder| format!(r"{}\{LIBRARY}", folder.trim_end_matches('\\'))).collect();
        let found = paths.iter().find_map(|path| {
            let wide: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
            let flags = LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32;
            let module = unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), flags) };
            (!module.is_null()).then(|| (module, path.clone()))
        });
        let (module, path) = found.ok_or_else(|| format!("the driver has no {LIBRARY} ({})", paths.join(", ")))?;
        let find = |name: &CStr| {
            unsafe { GetProcAddress(module, name.as_ptr().cast()) }
                .map(|f| f as usize)
                .ok_or_else(|| format!("{path} has no {}", name.to_string_lossy()))
        };
        let mut compiler = unsafe {
            Self {
                create: std::mem::transmute::<usize, Create>(find(c"nvPTXCompilerCreate")?),
                compile: std::mem::transmute::<usize, Compile>(find(c"nvPTXCompilerCompile")?),
                program_size: std::mem::transmute::<usize, Size>(find(c"nvPTXCompilerGetCompiledProgramSize")?),
                program: std::mem::transmute::<usize, Fill>(find(c"nvPTXCompilerGetCompiledProgram")?),
                log_size: std::mem::transmute::<usize, Size>(find(c"nvPTXCompilerGetErrorLogSize")?),
                log: std::mem::transmute::<usize, Fill>(find(c"nvPTXCompilerGetErrorLog")?),
                destroy: std::mem::transmute::<usize, Destroy>(find(c"nvPTXCompilerDestroy")?),
                version: [0; 2],
                path: path.clone(),
            }
        };
        let version = unsafe { std::mem::transmute::<usize, Version>(find(c"nvPTXCompilerGetVersion")?) };
        let [major, minor] = &mut compiler.version;
        unsafe { version(major, minor) };
        Ok(compiler)
    }

    pub(in crate::presentation::upscale) fn machine_code(&self, text: String, options: &[CString]) -> Result<Vec<u8>, String> {
        let text = CString::new(text).map_err(|_| "a text with a zero byte".to_owned())?;
        let options: Vec<*const c_char> = options.iter().map(|option| option.as_ptr()).collect();
        let mut program = Program { compiler: self, handle: std::ptr::null_mut() };
        let created = unsafe { (self.create)(&mut program.handle, text.count_bytes() + 1, text.as_ptr()) };
        if created != 0 {
            std::mem::forget(program);
            return Err(format!("the driver's compiler did not take the text (error {created})"));
        }
        let status = unsafe { (self.compile)(program.handle, options.len() as i32, options.as_ptr()) };
        if status != 0 {
            return Err(format!("the driver's compiler refused the text (error {status}): {}", program.said()));
        }
        program
            .read(self.program_size, self.program)
            .map_err(|status| format!("the driver's compiler did not give its machine code (error {status})"))
    }
}
