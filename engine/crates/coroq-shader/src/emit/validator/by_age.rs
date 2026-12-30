// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{Guid, Hresult, Object, Validator, method, release, required};

const IID_IDXC_VERSION_INFO: Guid = Guid(0xb04f_5b50, 0x2059, 0x4f12, [0xa8, 0xff, 0xa1, 0xe0, 0xcd, 0xe1, 0xcc, 0x7e]);
const HELD_AGAINST: [u32; 2] = [1, 8];

impl Validator {
    fn version(&self) -> Option<[u32; 2]> {
        unsafe {
            let mut info: Object = std::ptr::null_mut();
            let query: unsafe extern "system" fn(Object, *const Guid, *mut Object) -> Hresult = method(self.object, 0);
            if query(self.object, &IID_IDXC_VERSION_INFO, &mut info) < 0 || info.is_null() {
                return None;
            }
            let [mut major, mut minor] = [0; 2];
            let get: unsafe extern "system" fn(Object, *mut u32, *mut u32) -> Hresult = method(info, 3);
            let hr = get(info, &mut major, &mut minor);
            release(info);
            (hr >= 0).then_some([major, minor])
        }
    }

    pub(crate) fn accepts(&mut self, what: &str, container: &[u8]) {
        let Err(why) = self.validate(&mut container.to_vec()) else { return };
        let version = self.version();
        assert!(!counts(version, required()), "{what}: refused by the validator, version {version:?}: {why}");
        println!(
            "{what}: not judged, the validator {version:?} is older than {HELD_AGAINST:?} (COROQ_DXIL names another): {why}"
        );
    }
}

fn counts(version: Option<[u32; 2]>, required: bool) -> bool {
    required || version.is_none_or(|version| version >= HELD_AGAINST)
}

#[test]
fn a_refusal_counts_unless_the_validator_is_older_than_the_one_we_are_held_against() {
    for version in [None, Some([1, 8]), Some([1, 9]), Some([2, 0])] {
        assert!(counts(version, false), "{version:?}");
    }
    for version in [[1, 6], [1, 7]] {
        assert!(!counts(Some(version), false), "{version:?}");
        assert!(counts(Some(version), true), "{version:?} when a validator is required");
    }
}

#[test]
fn the_validator_of_this_pc_tells_its_version() {
    if let Ok(validator) = Validator::load(Validator::default_path().as_deref()) {
        let version = validator.version();
        println!("the validator is {version:?}");
        assert!(version.is_some());
    }
}
