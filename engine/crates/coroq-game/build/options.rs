// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;

use crate::facts::{Facts, Value};
use crate::schema::{Choice, Data, Error, Form, Int, Record, Shape, VariantTexts, field, variant};

const OFFSET: Shape = Shape::Int(Int::USIZE);
const EQ: &str = "Debug, Clone, Copy, PartialEq, Eq";

const KIND: Choice = Choice {
    path: "crate::settings::Kind",
    derives: EQ,
    variants: &[
        variant("bool", Data::Unit),
        variant("u32", Data::Unit),
        variant("i32", Data::Unit),
        variant("f32", Data::Unit),
    ],
};

const TARGET: Choice = Choice {
    path: "crate::settings::Target",
    derives: EQ,
    variants: &[
        variant(
            "field",
            Data::Named(&[
                field("at", OFFSET),
                field("kind", Shape::Choice(&KIND)),
            ]),
        ),
        variant(
            "upscaler_scale",
            Data::Unit,
        ),
        variant("render_scale", Data::Unit),
        variant("reflex", Data::Unit),
        variant("upscaler", Data::Unit),
        variant("sharpening", Data::Unit),
        variant(
            "frame_generation",
            Data::Unit,
        ),
        variant("frame_generator", Data::Unit),
        variant("texture_detail", Data::Unit),
        variant(
            "draw_distance",
            Data::Unit,
        ),
        variant(
            "crowd_density",
            Data::Unit,
        ),
        variant(
            "traffic_density",
            Data::Unit,
        ),
        variant(
            "output_size",
            Data::Named(&[
                field("width_at", OFFSET),
                field("height_at", OFFSET),
            ]),
        ),
    ],
};

const TAKES_EFFECT: Choice = Choice {
    path: "crate::settings::TakesEffect",
    derives: EQ,
    variants: &[
        variant(
            "now",
            Data::Unit,
        ),
        variant(
            "reset",
            Data::Unit,
        ),
        variant(
            "start",
            Data::Tuple(&[Shape::Text]),
        ),
    ],
};

const OPTION_PAGE: Choice = Choice {
    path: "crate::settings::OptionPage",
    derives: EQ,
    variants: &[
        variant("picture", Data::Unit),
        variant("untested", Data::Unit),
    ],
};

const OPTION_VALUE: Record = Record {
    form: Form::Struct("crate::settings::OptionValue"),
    derives: "Debug, Clone, Copy, PartialEq",
    fields: &[
        field("text", Shape::Text),
        field("value", Shape::Float),
    ],
};

const PLAYER_OPTION: Record = Record {
    form: Form::Struct("crate::settings::PlayerOption"),
    derives: "Debug, Clone, Copy",
    fields: &[
        field("key", Shape::Text),
        field("page", Shape::Choice(&OPTION_PAGE)),
        field("label", Shape::Text),
        field("about", Shape::Text),
        field("target", Shape::Choice(&TARGET)),
        field("choices", Shape::SliceOf(&Shape::Row(&OPTION_VALUE))),
        field("when", Shape::Choice(&TAKES_EFFECT)),
        field(
            "env",
            Shape::Optional(&Shape::Text),
        ),
    ],
};

const BY_CARD: &str = "DLSS where the card has it, XeSS on Intel Arc, else FSR";

pub const ENGINE_DEFAULTS: VariantTexts = VariantTexts {
    choice: &TARGET,
    method: "describe_engine_default",
    texts: &[
        ("upscaler_scale", "quality"),
        ("render_scale", "75%"),
        ("reflex", "on"),
        ("upscaler", BY_CARD),
        ("sharpening", "off"),
        ("frame_generation", "off"),
        ("frame_generator", BY_CARD),
        ("texture_detail", "full"),
        ("draw_distance", "100%"),
        ("crowd_density", "100%"),
        ("traffic_density", "100%"),
    ],
};

pub struct Constant {
    pub name: &'static str,
    pub key: &'static str,
    pub shape: Shape,
}

pub const CONSTANTS: &[Constant] = &[
    Constant {
        name: "SETTINGS_BLOCK_LEN",
        key: "block.len",
        shape: OFFSET,
    },
    Constant {
        name: "LEGACY_UI_AT",
        key: "block.legacy_ui_at",
        shape: OFFSET,
    },
    Constant {
        name: "LEGACY_UI_SIZE_AT",
        key: "block.legacy_ui_size_at",
        shape: OFFSET,
    },
    Constant {
        name: "PLAYER_OPTIONS",
        key: "option",
        shape: Shape::Sections(&PLAYER_OPTION, None),
    },
];

pub fn check_options(facts: &Facts) -> Result<(), Error> {
    let error = |key: &str, line: usize, message: String| Error {
        file: facts.file.clone(),
        line: Some(line),
        key: key.to_owned(),
        message,
    };
    let block_len = match facts.entries.get("block.len").map(|fact| &fact.value) {
        Some(Value::Int(len)) => *len,
        _ => return Ok(()),
    };
    let mut first_line_of_key: BTreeMap<&str, usize> = BTreeMap::new();
    for (key, fact) in facts.entries.range("option.".to_owned()..).take_while(|(key, _)| key.starts_with("option.")) {
        match (key.rsplit('.').next(), &fact.value) {
            (Some("key"), Value::Text(name)) => {
                if let Some(first) = first_line_of_key.insert(name.as_str(), fact.line) {
                    return Err(error(key, fact.line, format!("the option key {name:?} is already given at line {first}")));
                }
            }
            (Some("target"), Value::List(items)) => {
                let spans: Vec<(i128, i128)> = match items.as_slice() {
                    [Value::Word(word), Value::Int(at), Value::Word(kind)] if word == "field" => {
                        vec![(*at, if kind == "bool" { 1 } else { 4 })]
                    }
                    [Value::Word(word), Value::Int(width), Value::Int(height)] if word == "output_size" => {
                        vec![(*width, 4), (*height, 4)]
                    }
                    _ => Vec::new(),
                };
                if let Some((at, size)) = spans.into_iter().find(|&(at, size)| at + size > block_len) {
                    return Err(error(key, fact.line, format!("{size} bytes at {at:#X} run past the block's {block_len:#X}")));
                }
            }
            _ => {}
        }
    }
    Ok(())
}
