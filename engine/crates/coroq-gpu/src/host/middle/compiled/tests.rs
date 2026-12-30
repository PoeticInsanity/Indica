// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::PathBuf;
use std::time::Instant;

use windows::core::s;

use super::super::carried::{Program, Reads, Shape};
use super::super::{far, fog, light, panes, smears, strands};
use super::{code, taken};
use crate::host::compile;

fn shapes() -> [(&'static str, &'static Shape); 6] {
    [
        ("far", far::PASSES.shape()),
        ("fog", fog::PASSES.shape()),
        ("fog_at_rest", fog::rests::PASSES.shape()),
        ("light", light::PASSES.shape()),
        ("panes", panes::PASSES.shape()),
        ("smears", smears::PASSES.shape()),
    ]
}

fn all() -> Vec<(String, &'static [u8], String)> {
    let of_a_shape = |(name, shape): (&str, &'static Shape)| {
        let named = |(part, with_the_engine, source): (String, _, _)| (format!("{name}{part}"), with_the_engine, source);
        shape.programs.iter().filter_map(Program::with_the_engine_for_test).map(named).collect::<Vec<_>>()
    };
    let (with_the_engine, source) = strands::with_the_engine_for_test();
    let hair = ("strands".to_owned(), with_the_engine, source.to_owned());
    shapes().into_iter().flat_map(of_a_shape).chain([hair]).collect()
}

fn compiled_now(source: &str) -> Vec<u8> {
    compile(source, s!("main"), s!("cs_5_1")).expect("it compiles")
}

#[test]
fn what_comes_with_the_engine_is_what_its_source_gives() {
    let stale: Vec<_> = all().into_iter().filter(|(_, with_the_engine, source)| compiled_now(source) != *with_the_engine).collect();
    let stale: Vec<_> = stale.iter().map(|(name, with_the_engine, _)| (name, with_the_engine.len())).collect();
    assert!(stale.is_empty(), "no longer what their sources give, to be written again by compiles_them_again: {stale:?}");
}

#[test]
fn what_is_read_one_by_one_is_left_out_only_where_a_form_side_by_side_takes_its_place() {
    let left_out = |(name, shape): (&'static str, &Shape)| {
        assert!(shape.takes(Reads::OneByOne, false), "{name}");
        (!shape.takes(Reads::OneByOne, true)).then_some(name)
    };
    assert_eq!(shapes().into_iter().filter_map(left_out).collect::<Vec<_>>(), ["fog", "light"]);
}

#[test]
fn it_is_only_taken_when_asked_and_there() {
    assert_eq!([taken(true, b"code"), taken(false, b"code"), taken(true, b"")], [Some(b"code".as_slice()), None, None]);
}

#[test]
fn what_does_not_come_with_the_engine_is_compiled() {
    let source = "RWBuffer<uint> to : register(u0); [numthreads(1, 1, 1)] void main() { to[0] = 1; }";
    assert_eq!(code(&[], source).expect("it compiles"), compiled_now(source));
}

#[test]
#[ignore = "writes them where COROQ_COMPILED_TO says, and tells how long each takes"]
fn compiles_them_again() {
    let to = PathBuf::from(std::env::var_os("COROQ_COMPILED_TO").expect("where to write them"));
    let (mut took, mut bytes) = (0.0, 0);
    for (name, _, source) in all() {
        let since = Instant::now();
        let code = compiled_now(&source);
        let ms = since.elapsed().as_secs_f64() * 1e3;
        println!("{name}: {ms:.0} ms, {} bytes", code.len());
        (took, bytes) = (took + ms, bytes + code.len());
        std::fs::write(to.join(format!("{name}.cso")), code).expect("it is written");
    }
    println!("all: {took:.0} ms, {bytes} bytes");
}
