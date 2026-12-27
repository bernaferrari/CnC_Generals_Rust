#!/usr/bin/env python3
"""Compare original C++ and production Rust ScoreKeeper behavior.

The C++ executable compiles ScoreKeeper.cpp and its original header with only
minimal PreRTS/BaseType/GameCommon/Snapshot/GameState/KindOf/Player/ThingFactory/
ThingTemplate/Xfer/Object/GameLogic stubs (using exact retail Zero Hour KindOf
bit positions with ALLOW_SURRENDER undefined). The Rust executable compiles the
production score_keeper.rs module with a minimal ThingFactory/KindOfMask stub
and a no-op serde derive proc-macro compiled into the temp directory.

For each scenario case, compare counters, calculateScore, and
getTotalUnitsBuilt(validMask, invalidMask) / get_total_units_built_filtered
across built/removed/captured/destroyed/lost objects, under-construction flags,
money earned/spent, scoring-enabled toggling, and reset(playerIdx).
The distinct-template object count is outside this counter and mask comparison.

This is bounded host-compiler evidence, not a proof for untested inputs,
Xfer serialization, or signed integer overflow.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import subprocess
import sys
import tempfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[4]
CPP_SOURCE = "GeneralsMD/Code/GameEngine/Source/Common/RTS/ScoreKeeper.cpp"
CPP_INCLUDE = "GeneralsMD/Code/GameEngine/Include"
CPP_HEADER = "GeneralsMD/Code/GameEngine/Include/Common/ScoreKeeper.h"
RUST_SOURCE = "GeneralsRust/Code/GameEngine/Common/src/common/rts/score_keeper.rs"
DEFAULT_SCENARIO = "parity_scenarios/score_keeper.v1.json"
DEFAULT_GOLDEN = "parity_golden/score_keeper_cpp.v1.json"

MAX_PLAYER_COUNT = 16
I32_MIN = -(1 << 31)
I32_MAX = (1 << 31) - 1

EXPECTED_KINDOF_BITS = {
    "OBSTACLE": 0,
    "STRUCTURE": 7,
    "INFANTRY": 8,
    "VEHICLE": 9,
    "AIRCRAFT": 10,
    "SCORE": 35,
    "SCORE_CREATE": 36,
    "SCORE_DESTROY": 37,
}
FILTER_KINDOF_FLAGS = (
    "STRUCTURE",
    "INFANTRY",
    "VEHICLE",
    "AIRCRAFT",
    "SCORE",
    "SCORE_CREATE",
    "SCORE_DESTROY",
)

PRE_RTS_STUB = r'''#pragma once

#include <cstddef>
#include <cstdint>
#include <map>
#include <string>

using Int = std::int32_t;
using UnsignedInt = std::uint32_t;
using UnsignedShort = std::uint16_t;
using UnsignedByte = std::uint8_t;
using Bool = bool;

constexpr Bool TRUE = true;
constexpr Bool FALSE = false;

enum {
    MAX_PLAYER_COUNT = 16,
    OBJECT_STATUS_UNDER_CONSTRUCTION = 1 << 0,
    SC_INVALID_DATA = 1
};

#define DEBUG_CRASH(msg) ((void)0)

class AsciiString {
public:
    AsciiString() = default;
    explicit AsciiString(std::string s) : m_data(std::move(s)) {}
    const char* str() const { return m_data.c_str(); }

private:
    std::string m_data;
};
'''

BASE_TYPE_STUB = '#pragma once\n#include "PreRTS.h"\n'
GAME_STATE_STUB = '#pragma once\n#include "PreRTS.h"\n'

SNAPSHOT_STUB = r'''#pragma once
class Xfer;
class Snapshot {
public:
    Snapshot() = default;
    virtual ~Snapshot() = default;
protected:
    virtual void crc(Xfer* xfer) = 0;
    virtual void xfer(Xfer* xfer) = 0;
    virtual void loadPostProcess() = 0;
};
'''

KINDOF_STUB = r'''#pragma once
#include "PreRTS.h"

enum KindOfType {
    KINDOF_OBSTACLE = 0,
    KINDOF_STRUCTURE = 7,
    KINDOF_INFANTRY = 8,
    KINDOF_VEHICLE = 9,
    KINDOF_AIRCRAFT = 10,
    KINDOF_SCORE = 35,
    KINDOF_SCORE_CREATE = 36,
    KINDOF_SCORE_DESTROY = 37
};

struct KindOfMaskType {
    std::uint64_t lo = 0;
    std::uint64_t hi = 0;

    void set(KindOfType t) {
        Int bit = static_cast<Int>(t);
        if (bit >= 0 && bit < 64) {
            lo |= (std::uint64_t{1} << bit);
        } else if (bit >= 64 && bit < 128) {
            hi |= (std::uint64_t{1} << (bit - 64));
        }
    }

    Bool test(KindOfType t) const {
        Int bit = static_cast<Int>(t);
        if (bit >= 0 && bit < 64) {
            return (lo & (std::uint64_t{1} << bit)) != 0;
        }
        if (bit >= 64 && bit < 128) {
            return (hi & (std::uint64_t{1} << (bit - 64))) != 0;
        }
        return FALSE;
    }

    Bool testSetAndClear(const KindOfMaskType& mustBeSet,
                         const KindOfMaskType& mustBeClear) const {
        if ((lo & mustBeClear.lo) != 0 || (hi & mustBeClear.hi) != 0) {
            return FALSE;
        }
        return ((lo & mustBeSet.lo) == mustBeSet.lo) &&
               ((hi & mustBeSet.hi) == mustBeSet.hi);
    }
};

extern KindOfMaskType KINDOFMASK_NONE;
'''

PLAYER_STUB = r'''#pragma once
#include "PreRTS.h"

class Player {
public:
    explicit Player(Int index) : m_index(index) {}
    Int getPlayerIndex() const { return m_index; }

private:
    Int m_index;
};
'''

THING_TEMPLATE_STUB = r'''#pragma once
#include "PreRTS.h"
#include "Common/KindOf.h"

class ThingTemplate {
public:
    ThingTemplate(std::string name, KindOfMaskType mask)
        : m_name(std::move(name)), m_kindof(mask) {}

    AsciiString getName() const { return AsciiString(m_name); }
    Bool isKindOf(KindOfType t) const { return m_kindof.test(t); }
    Bool isKindOfMulti(const KindOfMaskType& mustBeSet,
                       const KindOfMaskType& mustBeClear) const {
        return m_kindof.testSetAndClear(mustBeSet, mustBeClear);
    }
    Bool isEquivalentTo(const ThingTemplate* other) const {
        return this == other;
    }

private:
    std::string m_name;
    KindOfMaskType m_kindof;
};
'''

THING_FACTORY_STUB = r'''#pragma once
#include "PreRTS.h"
#include "Common/ThingTemplate.h"

class ThingFactory {
public:
    const ThingTemplate* findTemplate(const AsciiString& name) const {
        auto it = m_templates.find(name.str());
        return it == m_templates.end() ? nullptr : it->second;
    }
    void registerTemplate(const std::string& name, const ThingTemplate* tmpl) {
        m_templates[name] = tmpl;
    }

private:
    std::map<std::string, const ThingTemplate*> m_templates;
};

extern ThingFactory* TheThingFactory;
'''

XFER_STUB = r'''#pragma once
#include "PreRTS.h"

using XferVersion = UnsignedByte;

enum XferMode {
    XFER_INVALID = 0,
    XFER_SAVE,
    XFER_LOAD,
    XFER_CRC
};

class Xfer {
public:
    virtual ~Xfer() = default;
    virtual XferMode getXferMode() { return XFER_SAVE; }
    virtual void xferVersion(XferVersion*, XferVersion) {}
    virtual void xferUnsignedShort(UnsignedShort*) {}
    virtual void xferAsciiString(AsciiString*) {}
    virtual void xferInt(Int*) {}
    virtual void xferUser(void*, Int) {}
};
'''

OBJECT_STUB = r'''#pragma once
#include "PreRTS.h"
#include "Common/Player.h"
#include "Common/ThingTemplate.h"

class Object {
public:
    Object(const ThingTemplate* tmpl, const Player* owner, Bool underConstruction)
        : m_template(tmpl), m_owner(owner), m_underConstruction(underConstruction) {}

    const ThingTemplate* getTemplate() const { return m_template; }
    const Player* getControllingPlayer() const { return m_owner; }
    Bool testStatus(UnsignedInt bit) const {
        if (bit == OBJECT_STATUS_UNDER_CONSTRUCTION) {
            return m_underConstruction;
        }
        return FALSE;
    }

private:
    const ThingTemplate* m_template;
    const Player* m_owner;
    Bool m_underConstruction;
};
'''

GAME_LOGIC_STUB = r'''#pragma once
#include "PreRTS.h"

class GameLogic {
public:
    Bool isScoringEnabled() const { return m_scoringEnabled; }
    void setScoringEnabled(Bool enabled) { m_scoringEnabled = enabled; }

private:
    Bool m_scoringEnabled = TRUE;
};

extern GameLogic* TheGameLogic;
'''

CPP_DRIVER = r'''#include "PreRTS.h"
#include "Common/KindOf.h"
#include "Common/Player.h"
#include "Common/ScoreKeeper.h"
#include "Common/ThingFactory.h"
#include "Common/ThingTemplate.h"
#include "GameLogic/GameLogic.h"
#include "GameLogic/Object.h"

#include <iostream>
#include <memory>
#include <stdexcept>
#include <string>
#include <vector>

KindOfMaskType KINDOFMASK_NONE;
static ThingFactory g_thing_factory;
ThingFactory* TheThingFactory = &g_thing_factory;
static GameLogic g_game_logic;
GameLogic* TheGameLogic = &g_game_logic;

struct FilterQuery {
    KindOfMaskType valid;
    KindOfMaskType invalid;
};

static KindOfMaskType mask_from_halves(std::uint64_t hi, std::uint64_t lo) {
    KindOfMaskType mask;
    mask.hi = hi;
    mask.lo = lo;
    return mask;
}

static void emit_snapshot(ScoreKeeper& keeper,
                          const std::vector<FilterQuery>& queries,
                          std::size_t snapshot_idx) {
    Int score = keeper.calculateScore();
    std::cout << "snapshot " << snapshot_idx
              << " money_earned=" << keeper.getTotalMoneyEarned()
              << " money_spent=" << keeper.getTotalMoneySpent()
              << " units_built=" << keeper.getTotalUnitsBuilt()
              << " units_lost=" << keeper.getTotalUnitsLost()
              << " units_destroyed=" << keeper.getTotalUnitsDestroyed()
              << " buildings_built=" << keeper.getTotalBuildingsBuilt()
              << " buildings_lost=" << keeper.getTotalBuildingsLost()
              << " buildings_destroyed=" << keeper.getTotalBuildingsDestroyed()
              << " tech_captured=" << keeper.getTotalTechBuildingsCaptured()
              << " faction_captured=" << keeper.getTotalFactionBuildingsCaptured()
              << " score=" << score
              << '\n';
    for (std::size_t q = 0; q < queries.size(); ++q) {
        std::cout << "filter " << q << ' '
                  << keeper.getTotalUnitsBuilt(queries[q].valid, queries[q].invalid)
                  << '\n';
    }
}

int main() {
    std::size_t template_count = 0;
    if (!(std::cin >> template_count)) {
        return 1;
    }
    std::map<std::string, std::unique_ptr<ThingTemplate>> templates;
    for (std::size_t i = 0; i < template_count; ++i) {
        std::string name;
        std::uint64_t hi = 0;
        std::uint64_t lo = 0;
        std::cin >> name >> hi >> lo;
        auto tmpl = std::make_unique<ThingTemplate>(name, mask_from_halves(hi, lo));
        g_thing_factory.registerTemplate(name, tmpl.get());
        templates.emplace(std::move(name), std::move(tmpl));
    }

    std::size_t query_count = 0;
    std::cin >> query_count;
    std::vector<FilterQuery> queries;
    queries.reserve(query_count);
    for (std::size_t i = 0; i < query_count; ++i) {
        std::uint64_t vhi = 0, vlo = 0, ihi = 0, ilo = 0;
        std::cin >> vhi >> vlo >> ihi >> ilo;
        queries.push_back(FilterQuery{mask_from_halves(vhi, vlo), mask_from_halves(ihi, ilo)});
    }

    std::vector<Player> players;
    players.reserve(MAX_PLAYER_COUNT);
    for (Int i = 0; i < MAX_PLAYER_COUNT; ++i) {
        players.emplace_back(i);
    }

    auto require_template = [&](const std::string& name) -> const ThingTemplate* {
        auto it = templates.find(name);
        if (it == templates.end()) {
            throw std::runtime_error("unknown template: " + name);
        }
        return it->second.get();
    };

    std::size_t case_count = 0;
    std::cin >> case_count;
    for (std::size_t case_idx = 0; case_idx < case_count; ++case_idx) {
        std::string case_name;
        std::size_t step_count = 0;
        std::cin >> case_name >> step_count;

        g_game_logic.setScoringEnabled(TRUE);
        ScoreKeeper keeper;
        std::size_t snapshot_idx = 0;
        std::cout << "case " << case_name << '\n';

        for (std::size_t s = 0; s < step_count; ++s) {
            std::string op;
            std::cin >> op;
            if (op == "RESET") {
                Int player_idx = 0;
                std::cin >> player_idx;
                keeper.reset(player_idx);
            } else if (op == "SET_SCORING") {
                Int enabled = 0;
                std::cin >> enabled;
                g_game_logic.setScoringEnabled(enabled != 0 ? TRUE : FALSE);
            } else if (op == "ADD_MONEY_EARNED") {
                Int amount = 0;
                std::cin >> amount;
                keeper.addMoneyEarned(amount);
            } else if (op == "ADD_MONEY_SPENT") {
                Int amount = 0;
                std::cin >> amount;
                keeper.addMoneySpent(amount);
            } else if (op == "ADD_BUILT") {
                std::string tmpl_name;
                Int under = 0;
                std::cin >> tmpl_name >> under;
                Object obj(require_template(tmpl_name), &players[0], under != 0);
                keeper.addObjectBuilt(&obj);
            } else if (op == "REMOVE_BUILT") {
                std::string tmpl_name;
                std::cin >> tmpl_name;
                Object obj(require_template(tmpl_name), &players[0], FALSE);
                keeper.removeObjectBuilt(&obj);
            } else if (op == "ADD_CAPTURED") {
                std::string tmpl_name;
                std::cin >> tmpl_name;
                Object obj(require_template(tmpl_name), &players[0], FALSE);
                keeper.addObjectCaptured(&obj);
            } else if (op == "ADD_DESTROYED") {
                std::string tmpl_name;
                Int player_idx = 0;
                Int under = 0;
                std::cin >> tmpl_name >> player_idx >> under;
                if (player_idx < 0 || player_idx >= MAX_PLAYER_COUNT) {
                    throw std::runtime_error("player_index out of range");
                }
                Object obj(require_template(tmpl_name), &players[player_idx], under != 0);
                keeper.addObjectDestroyed(&obj);
            } else if (op == "ADD_LOST") {
                std::string tmpl_name;
                Int under = 0;
                std::cin >> tmpl_name >> under;
                Object obj(require_template(tmpl_name), &players[0], under != 0);
                keeper.addObjectLost(&obj);
            } else if (op == "SNAPSHOT") {
                emit_snapshot(keeper, queries, snapshot_idx++);
            } else {
                throw std::runtime_error("unknown op: " + op);
            }
        }

        emit_snapshot(keeper, queries, snapshot_idx);
        std::cout << "end\n";
    }
    return 0;
}
'''

SERDE_STUB_SRC = r'''extern crate proc_macro;
use proc_macro::TokenStream;

#[proc_macro_derive(Serialize)]
pub fn derive_serialize(_item: TokenStream) -> TokenStream {
    TokenStream::new()
}

#[proc_macro_derive(Deserialize)]
pub fn derive_deserialize(_item: TokenStream) -> TokenStream {
    TokenStream::new()
}
'''

RUST_SCORE_MODULE = r'''mod common {
    pub mod game_common {
        pub const MAX_PLAYER_COUNT: usize = 16;
    }
    pub mod system {
        pub mod kind_of {
            #[derive(Debug, Clone, Copy, PartialEq, Eq)]
            pub struct KindOfMask(u128);

            impl KindOfMask {
                pub const OBSTACLE: Self = Self(1u128 << 0);
                pub const STRUCTURE: Self = Self(1u128 << 7);
                pub const INFANTRY: Self = Self(1u128 << 8);
                pub const VEHICLE: Self = Self(1u128 << 9);
                pub const AIRCRAFT: Self = Self(1u128 << 10);
                pub const SCORE: Self = Self(1u128 << 35);
                pub const SCORE_CREATE: Self = Self(1u128 << 36);
                pub const SCORE_DESTROY: Self = Self(1u128 << 37);

                pub const fn bits(self) -> u128 {
                    self.0
                }
            }
        }
    }
    pub mod thing {
        pub mod thing_factory {
            use std::collections::HashMap;
            use std::sync::{Mutex, MutexGuard, OnceLock};

            pub struct ThingTemplateStub {
                name: String,
                kindof_bits: u128,
            }

            impl ThingTemplateStub {
                pub fn get_kindof_bits(&self) -> u128 {
                    self.kindof_bits
                }

                pub fn is_equivalent_to(&self, other: &Self) -> bool {
                    self.name == other.name
                }
            }

            pub struct ThingFactoryStub {
                templates: HashMap<String, ThingTemplateStub>,
            }

            impl ThingFactoryStub {
                pub fn new() -> Self {
                    Self {
                        templates: HashMap::new(),
                    }
                }

                pub fn insert(&mut self, name: String, kindof_bits: u128) {
                    self.templates
                        .insert(name.clone(), ThingTemplateStub { name, kindof_bits });
                }

                pub fn find_effective_template(&self, name: &str) -> Option<&ThingTemplateStub> {
                    self.templates.get(name)
                }

                pub fn find_template(
                    &self,
                    name: &str,
                    _case_sensitive: bool,
                ) -> Option<&ThingTemplateStub> {
                    self.templates.get(name)
                }
            }

            static FACTORY: OnceLock<Mutex<Option<ThingFactoryStub>>> = OnceLock::new();

            pub fn get_thing_factory() -> Result<MutexGuard<'static, Option<ThingFactoryStub>>, ()> {
                Ok(FACTORY
                    .get_or_init(|| Mutex::new(Some(ThingFactoryStub::new())))
                    .lock()
                    .unwrap())
            }
        }
    }
    pub mod rts {
        #[path = r#"__RUST_MODULE__"#]
        pub mod score_keeper;
    }
}

'''

RUST_DRIVER = r'''use common::rts::score_keeper::{
    raw_mask_from_retail_bits_for_control, score_mask_from_retail_bits, KindOfMaskType,
    ScoreKeeper, MAX_PLAYER_COUNT,
};
use common::system::kind_of::KindOfMask;
use common::thing::thing_factory::get_thing_factory;
use std::collections::HashMap;
use std::io::{self, Read};

fn next_token<'a>(tokens: &mut impl Iterator<Item = &'a str>) -> &'a str {
    tokens.next().expect("unexpected end of input")
}

fn bits_from_halves(hi: u64, lo: u64) -> u128 {
    ((hi as u128) << 64) | (lo as u128)
}

fn mask_for_mode(retail_bits: u128, raw_no_remap: bool) -> KindOfMaskType {
    if raw_no_remap {
        raw_mask_from_retail_bits_for_control(retail_bits)
    } else {
        score_mask_from_retail_bits(retail_bits)
    }
}

fn emit_snapshot(
    keeper: &mut ScoreKeeper,
    queries: &[(u128, u128)],
    snapshot_idx: usize,
    raw_filter_no_remap: bool,
) {
    let score = keeper.calculate_score();
    println!(
        "snapshot {snapshot_idx} money_earned={} money_spent={} units_built={} units_lost={} units_destroyed={} buildings_built={} buildings_lost={} buildings_destroyed={} tech_captured={} faction_captured={} score={score}",
        keeper.get_total_money_earned(),
        keeper.get_total_money_spent(),
        keeper.get_total_units_built(),
        keeper.get_total_units_lost(),
        keeper.get_total_units_destroyed(),
        keeper.get_total_buildings_built(),
        keeper.get_total_buildings_lost(),
        keeper.get_total_buildings_destroyed(),
        keeper.get_total_tech_buildings_captured(),
        keeper.get_total_faction_buildings_captured(),
    );
    for (q, &(valid_bits, invalid_bits)) in queries.iter().enumerate() {
        let valid = mask_for_mode(valid_bits, raw_filter_no_remap);
        let invalid = mask_for_mode(invalid_bits, raw_filter_no_remap);
        println!(
            "filter {q} {}",
            keeper.get_total_units_built_filtered(&valid, &invalid)
        );
    }
}

fn main() {
    assert_eq!(MAX_PLAYER_COUNT, 16);
    assert_eq!(KindOfMask::OBSTACLE.bits(), 1u128 << 0);
    assert_eq!(KindOfMask::STRUCTURE.bits(), 1u128 << 7);
    assert_eq!(KindOfMask::INFANTRY.bits(), 1u128 << 8);
    assert_eq!(KindOfMask::VEHICLE.bits(), 1u128 << 9);
    assert_eq!(KindOfMask::AIRCRAFT.bits(), 1u128 << 10);
    assert_eq!(KindOfMask::SCORE.bits(), 1u128 << 35);
    assert_eq!(KindOfMask::SCORE_CREATE.bits(), 1u128 << 36);
    assert_eq!(KindOfMask::SCORE_DESTROY.bits(), 1u128 << 37);

    let mode = std::env::args().nth(1).unwrap_or_else(|| "production".to_string());
    let (raw_filter_no_remap, raw_add_no_remap) = match mode.as_str() {
        "production" => (false, false),
        "raw-kindof-filter-no-remap" => (true, false),
        "raw-kindof-add-no-remap" => (false, true),
        other => panic!("unknown driver mode: {other}"),
    };

    let mut input = String::new();
    io::stdin().read_to_string(&mut input).unwrap();
    let mut tokens = input.split_whitespace();

    let template_count: usize = next_token(&mut tokens).parse().unwrap();
    let mut template_bits: HashMap<String, u128> = HashMap::new();
    {
        let mut guard = get_thing_factory().unwrap();
        let factory = guard.as_mut().unwrap();
        for _ in 0..template_count {
            let name = next_token(&mut tokens).to_string();
            let hi: u64 = next_token(&mut tokens).parse().unwrap();
            let lo: u64 = next_token(&mut tokens).parse().unwrap();
            let bits = bits_from_halves(hi, lo);
            factory.insert(name.clone(), bits);
            template_bits.insert(name, bits);
        }
    }

    let query_count: usize = next_token(&mut tokens).parse().unwrap();
    let mut queries = Vec::with_capacity(query_count);
    for _ in 0..query_count {
        let vhi: u64 = next_token(&mut tokens).parse().unwrap();
        let vlo: u64 = next_token(&mut tokens).parse().unwrap();
        let ihi: u64 = next_token(&mut tokens).parse().unwrap();
        let ilo: u64 = next_token(&mut tokens).parse().unwrap();
        queries.push((bits_from_halves(vhi, vlo), bits_from_halves(ihi, ilo)));
    }

    let case_count: usize = next_token(&mut tokens).parse().unwrap();
    for _ in 0..case_count {
        let case_name = next_token(&mut tokens);
        let step_count: usize = next_token(&mut tokens).parse().unwrap();

        let mut keeper = ScoreKeeper::new();
        let mut snapshot_idx = 0usize;
        println!("case {case_name}");

        for _ in 0..step_count {
            match next_token(&mut tokens) {
                "RESET" => {
                    let player_idx: i32 = next_token(&mut tokens).parse().unwrap();
                    keeper.reset(player_idx);
                }
                "SET_SCORING" => {
                    let enabled: i32 = next_token(&mut tokens).parse().unwrap();
                    keeper.set_scoring_enabled(enabled != 0);
                }
                "ADD_MONEY_EARNED" => {
                    let amount: i32 = next_token(&mut tokens).parse().unwrap();
                    keeper.add_money_earned(amount);
                }
                "ADD_MONEY_SPENT" => {
                    let amount: i32 = next_token(&mut tokens).parse().unwrap();
                    keeper.add_money_spent(amount);
                }
                "ADD_BUILT" => {
                    let tmpl_name = next_token(&mut tokens);
                    let under: i32 = next_token(&mut tokens).parse().unwrap();
                    let bits = *template_bits.get(tmpl_name).expect("unknown template");
                    let mask = mask_for_mode(bits, raw_add_no_remap);
                    keeper.add_object_built(tmpl_name, &mask, under != 0);
                }
                "REMOVE_BUILT" => {
                    let tmpl_name = next_token(&mut tokens);
                    let bits = *template_bits.get(tmpl_name).expect("unknown template");
                    let mask = mask_for_mode(bits, raw_add_no_remap);
                    keeper.remove_object_built(tmpl_name, &mask);
                }
                "ADD_CAPTURED" => {
                    let tmpl_name = next_token(&mut tokens);
                    let bits = *template_bits.get(tmpl_name).expect("unknown template");
                    let mask = mask_for_mode(bits, raw_add_no_remap);
                    keeper.add_object_captured(tmpl_name, &mask);
                }
                "ADD_DESTROYED" => {
                    let tmpl_name = next_token(&mut tokens);
                    let player_idx: usize = next_token(&mut tokens).parse().unwrap();
                    let under: i32 = next_token(&mut tokens).parse().unwrap();
                    let bits = *template_bits.get(tmpl_name).expect("unknown template");
                    let mask = mask_for_mode(bits, raw_add_no_remap);
                    keeper.add_object_destroyed(tmpl_name, &mask, player_idx, under != 0);
                }
                "ADD_LOST" => {
                    let tmpl_name = next_token(&mut tokens);
                    let under: i32 = next_token(&mut tokens).parse().unwrap();
                    let bits = *template_bits.get(tmpl_name).expect("unknown template");
                    let mask = mask_for_mode(bits, raw_add_no_remap);
                    keeper.add_object_lost(tmpl_name, &mask, under != 0);
                }
                "SNAPSHOT" => {
                    emit_snapshot(&mut keeper, &queries, snapshot_idx, raw_filter_no_remap);
                    snapshot_idx += 1;
                }
                other => panic!("unknown op: {other}"),
            }
        }

        emit_snapshot(&mut keeper, &queries, snapshot_idx, raw_filter_no_remap);
        println!("end");
    }
}
'''


def run(command: list[str], *, input_text: str | None = None) -> str:
    return subprocess.run(
        command, input=input_text, text=True, capture_output=True, check=True, timeout=60
    ).stdout


def _check_ascii_token(value: object, label: str) -> str:
    if (
        not isinstance(value, str)
        or not value
        or not value.isascii()
        or any(ch.isspace() for ch in value)
    ):
        raise ValueError(f"{label} must be a nonempty ASCII token with no whitespace")
    return value


def _check_i32(value: object, label: str) -> int:
    if type(value) is not int or not (I32_MIN <= value <= I32_MAX):
        raise ValueError(f"{label} must be an i32 integer")
    return value


def _check_player_index(value: object, label: str) -> int:
    if type(value) is not int or not (0 <= value < MAX_PLAYER_COUNT):
        raise ValueError(f"{label} must be an integer in 0..{MAX_PLAYER_COUNT - 1}")
    return value


def _mask_halves(flags: object, allowed: set[str], label: str) -> tuple[int, int]:
    if not isinstance(flags, list) or any(not isinstance(flag, str) for flag in flags):
        raise ValueError(f"{label} must be an array of strings")
    if len(flags) != len(set(flags)):
        raise ValueError(f"{label} contains duplicate KindOf flags: {flags!r}")
    mask = 0
    for flag in flags:
        if flag not in allowed:
            raise ValueError(f"{label} contains disallowed KindOf flag {flag!r}")
        mask |= 1 << EXPECTED_KINDOF_BITS[flag]
    return mask >> 64, mask & ((1 << 64) - 1)


def validate_scenario(scenario: dict) -> tuple[list[tuple[str, int, int]], list[tuple[int, int, int, int]], list[dict]]:
    if scenario.get("schema") != "generals.score_keeper.scenario.v1":
        raise ValueError("unsupported score keeper scenario schema")
    if not isinstance(scenario.get("scenario"), str) or not scenario["scenario"]:
        raise ValueError("scenario must have a nonempty name")
    if scenario.get("kindof_bits") != EXPECTED_KINDOF_BITS:
        raise ValueError(f"kindof_bits must match retail ZH layout {EXPECTED_KINDOF_BITS}")

    raw_templates = scenario.get("templates")
    if not isinstance(raw_templates, dict) or not raw_templates:
        raise ValueError("templates must be a nonempty object")
    all_flags = set(EXPECTED_KINDOF_BITS)
    template_names: set[str] = set()
    templates: list[tuple[str, int, int]] = []
    for name, flags in raw_templates.items():
        token = _check_ascii_token(name, f"template {name!r}")
        hi, lo = _mask_halves(flags, all_flags, f"template {token}.kindof")
        template_names.add(token)
        templates.append((token, hi, lo))

    raw_queries = scenario.get("filter_queries")
    if not isinstance(raw_queries, list) or not raw_queries:
        raise ValueError("filter_queries must be a nonempty array")
    filter_allowed = set(FILTER_KINDOF_FLAGS)
    queries: list[tuple[int, int, int, int]] = []
    for idx, query in enumerate(raw_queries):
        if not isinstance(query, dict):
            raise ValueError(f"filter_queries[{idx}] must be an object")
        vhi, vlo = _mask_halves(query.get("valid"), filter_allowed, f"filter_queries[{idx}].valid")
        ihi, ilo = _mask_halves(query.get("invalid"), filter_allowed, f"filter_queries[{idx}].invalid")
        queries.append((vhi, vlo, ihi, ilo))

    raw_cases = scenario.get("cases")
    if not isinstance(raw_cases, list) or not raw_cases:
        raise ValueError("cases must be a nonempty array")
    parsed_cases: list[dict] = []
    seen_names: set[str] = set()
    total_snapshots = 0

    for idx, case in enumerate(raw_cases):
        if not isinstance(case, dict):
            raise ValueError(f"cases[{idx}] must be an object")
        name = _check_ascii_token(case.get("name"), f"cases[{idx}].name")
        if name in seen_names:
            raise ValueError(f"duplicate case name: {name}")
        seen_names.add(name)

        raw_steps = case.get("steps")
        if not isinstance(raw_steps, list):
            raise ValueError(f"case {name}: steps must be an array")
        steps: list[dict] = []
        case_snapshots = 1  # final snapshot is always emitted
        for s_idx, step in enumerate(raw_steps):
            if not isinstance(step, dict):
                raise ValueError(f"case {name}: step {s_idx} must be an object")
            op = step.get("op")
            if op == "reset":
                steps.append({
                    "op": "RESET",
                    "player_index": _check_player_index(step.get("player_index"), f"{name}[{s_idx}].player_index"),
                })
            elif op == "set_scoring_enabled":
                enabled = step.get("enabled")
                if type(enabled) is not bool:
                    raise ValueError(f"{name}[{s_idx}].enabled must be a boolean")
                steps.append({"op": "SET_SCORING", "enabled": enabled})
            elif op in ("add_money_earned", "add_money_spent"):
                steps.append({
                    "op": op.upper(),
                    "amount": _check_i32(step.get("amount"), f"{name}[{s_idx}].amount"),
                })
            elif op in ("add_built", "add_lost"):
                tmpl = _check_ascii_token(step.get("template"), f"{name}[{s_idx}].template")
                if tmpl not in template_names:
                    raise ValueError(f"{name}[{s_idx}]: unknown template {tmpl!r}")
                under = step.get("under_construction")
                if type(under) is not bool:
                    raise ValueError(f"{name}[{s_idx}].under_construction must be a boolean")
                steps.append({"op": op.upper(), "template": tmpl, "under_construction": under})
            elif op in ("remove_built", "add_captured"):
                tmpl = _check_ascii_token(step.get("template"), f"{name}[{s_idx}].template")
                if tmpl not in template_names:
                    raise ValueError(f"{name}[{s_idx}]: unknown template {tmpl!r}")
                steps.append({"op": op.upper(), "template": tmpl})
            elif op == "add_destroyed":
                tmpl = _check_ascii_token(step.get("template"), f"{name}[{s_idx}].template")
                if tmpl not in template_names:
                    raise ValueError(f"{name}[{s_idx}]: unknown template {tmpl!r}")
                player_idx = _check_player_index(step.get("player_index"), f"{name}[{s_idx}].player_index")
                under = step.get("under_construction")
                if type(under) is not bool:
                    raise ValueError(f"{name}[{s_idx}].under_construction must be a boolean")
                steps.append({
                    "op": "ADD_DESTROYED",
                    "template": tmpl,
                    "player_index": player_idx,
                    "under_construction": under,
                })
            elif op == "snapshot":
                case_snapshots += 1
                steps.append({"op": "SNAPSHOT"})
            else:
                raise ValueError(f"case {name}: unsupported step op {op!r}")

        total_snapshots += case_snapshots
        parsed_cases.append({"name": name, "steps": steps})

    if type(scenario.get("expected_cases")) is not int or scenario["expected_cases"] != len(parsed_cases):
        raise ValueError("expected_cases does not match scenario case count")
    if type(scenario.get("expected_snapshots")) is not int or scenario["expected_snapshots"] != total_snapshots:
        raise ValueError("expected_snapshots does not match total snapshot count")
    if type(scenario.get("expected_filter_queries")) is not int or scenario["expected_filter_queries"] != len(queries):
        raise ValueError("expected_filter_queries does not match filter_queries length")

    return templates, queries, parsed_cases


def encode_input(
    templates: list[tuple[str, int, int]],
    queries: list[tuple[int, int, int, int]],
    parsed_cases: list[dict],
) -> str:
    lines = [str(len(templates))]
    for name, hi, lo in templates:
        lines.append(f"{name} {hi} {lo}")
    lines.append(str(len(queries)))
    for vhi, vlo, ihi, ilo in queries:
        lines.append(f"{vhi} {vlo} {ihi} {ilo}")
    lines.append(str(len(parsed_cases)))
    for case in parsed_cases:
        lines.append(f"{case['name']} {len(case['steps'])}")
        for step in case["steps"]:
            op = step["op"]
            if op == "RESET":
                lines.append(f"RESET {step['player_index']}")
            elif op == "SET_SCORING":
                lines.append(f"SET_SCORING {1 if step['enabled'] else 0}")
            elif op in ("ADD_MONEY_EARNED", "ADD_MONEY_SPENT"):
                lines.append(f"{op} {step['amount']}")
            elif op in ("ADD_BUILT", "ADD_LOST"):
                lines.append(f"{op} {step['template']} {1 if step['under_construction'] else 0}")
            elif op in ("REMOVE_BUILT", "ADD_CAPTURED"):
                lines.append(f"{op} {step['template']}")
            elif op == "ADD_DESTROYED":
                lines.append(
                    f"ADD_DESTROYED {step['template']} {step['player_index']} "
                    f"{1 if step['under_construction'] else 0}"
                )
            elif op == "SNAPSHOT":
                lines.append("SNAPSHOT")
    return "\n".join(lines) + "\n"


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def golden_record(
    repo: Path, scenario_path: Path, scenario: dict, output: str, count: int
) -> dict:
    return {
        "schema": "generals.score_keeper.cpp_golden.v1",
        "scenario": scenario["scenario"],
        "scenario_sha256": sha256(scenario_path.read_bytes()),
        "cpp_source_sha256": sha256((repo / CPP_SOURCE).read_bytes()),
        "cpp_header_sha256": sha256((repo / CPP_HEADER).read_bytes()),
        "cases": count,
        "cpp_output_sha256": sha256(output.encode("utf-8")),
    }


def records(output: str, parsed_cases: list[dict]) -> list[list[str]]:
    groups = [group.splitlines() for group in output.split("end\n")]
    if groups[-1] != []:
        raise AssertionError("producer omitted final end marker or emitted trailing data")
    groups.pop()
    if len(groups) != len(parsed_cases):
        raise AssertionError(
            f"producer returned {len(groups)} cases, expected {len(parsed_cases)}"
        )
    return groups


def first_difference(
    expected: list[list[str]], actual: list[list[str]], parsed_cases: list[dict]
) -> str | None:
    for case_idx, (left, right) in enumerate(zip(expected, actual)):
        for line_idx in range(max(len(left), len(right))):
            cpp = left[line_idx] if line_idx < len(left) else "<end>"
            rust = right[line_idx] if line_idx < len(right) else "<end>"
            if cpp != rust:
                case_name = parsed_cases[case_idx]["name"]
                return (
                    f"case {case_idx} ({case_name}), record {line_idx}: "
                    f"C++={cpp!r}, Rust={rust!r}"
                )
    return None


def write_cpp_stubs(work: Path) -> None:
    (work / "Common").mkdir()
    (work / "GameLogic").mkdir()
    (work / "PreRTS.h").write_text(PRE_RTS_STUB)
    (work / "Common" / "GameState.h").write_text(GAME_STATE_STUB)
    (work / "Common" / "Snapshot.h").write_text(SNAPSHOT_STUB)
    (work / "Common" / "KindOf.h").write_text(KINDOF_STUB)
    (work / "Common" / "Player.h").write_text(PLAYER_STUB)
    (work / "Common" / "ThingTemplate.h").write_text(THING_TEMPLATE_STUB)
    (work / "Common" / "ThingFactory.h").write_text(THING_FACTORY_STUB)
    (work / "Common" / "Xfer.h").write_text(XFER_STUB)
    (work / "GameLogic" / "Object.h").write_text(OBJECT_STUB)
    (work / "GameLogic" / "GameLogic.h").write_text(GAME_LOGIC_STUB)


def build_score_driver(rustc: str, work: Path, module: Path, driver: str) -> Path:
    """Compile a probe against ScoreKeeper with shared stubs for unused dependencies."""
    serde_src = work / "serde_stub.rs"
    serde_src.write_text(SERDE_STUB_SRC)
    serde_ext = "dylib" if sys.platform == "darwin" else "dll" if sys.platform == "win32" else "so"
    serde_lib = work / f"libserde.{serde_ext}"
    if sys.platform == "win32":
        serde_lib = work / "serde.dll"
    run([
        rustc, "--edition=2024", "--crate-name", "serde",
        "--crate-type=proc-macro", str(serde_src), "-o", str(serde_lib),
    ])

    rust_driver = work / "driver.rs"
    rust_driver.write_text(RUST_SCORE_MODULE.replace("__RUST_MODULE__", str(module)) + driver)
    rust_binary = work / "ported"
    run([
        rustc, "--edition=2024", "-A", "dead_code",
        "--extern", f"serde={serde_lib}",
        str(rust_driver), "-o", str(rust_binary),
    ])
    return rust_binary


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo-root", type=Path, default=ROOT)
    parser.add_argument("--cxx", default="c++")
    parser.add_argument("--rustc", default="rustc")
    parser.add_argument("--scenario", type=Path, default=Path(DEFAULT_SCENARIO))
    parser.add_argument("--golden", type=Path, default=Path(DEFAULT_GOLDEN))
    parser.add_argument(
        "--update-golden",
        action="store_true",
        help="replace the pinned C++ digest after reviewing source/fixture drift",
    )
    args = parser.parse_args()
    repo = args.repo_root.resolve()
    scenario_path = args.scenario if args.scenario.is_absolute() else repo / args.scenario
    golden_path = args.golden if args.golden.is_absolute() else repo / args.golden
    scenario = json.loads(scenario_path.read_text())
    templates, queries, parsed_cases = validate_scenario(scenario)
    input_text = encode_input(templates, queries, parsed_cases)
    total_snapshots = scenario["expected_snapshots"]

    with tempfile.TemporaryDirectory(prefix="generals-score-keeper-") as temp:
        work = Path(temp)
        write_cpp_stubs(work)

        cpp_driver = work / "driver.cpp"
        cpp_driver.write_text(CPP_DRIVER)

        rust_source = repo / RUST_SOURCE
        # score_keeper.rs starts with inner doc comments (`//!`), so load it via
        # #[path] rather than include!. Append a tiny safe constructor in the temp
        # copy only so the negative controls can pass raw retail KindOf bits
        # without remapping, because KindOfMaskType::bits is private.
        rust_module = work / "score_keeper_module.rs"
        rust_module.write_text(
            rust_source.read_text()
            + "\npub fn raw_mask_from_retail_bits_for_control(bits: u128) -> KindOfMaskType {\n"
            + "    KindOfMaskType { bits: bits as u64 }\n"
            + "}\n"
        )
        rust_binary = build_score_driver(args.rustc, work, rust_module, RUST_DRIVER)
        cpp_binary = work / "original"
        run([
            args.cxx, "-std=c++17", "-O0",
            "-I", str(work), "-I", str(repo / CPP_INCLUDE),
            str(repo / CPP_SOURCE), str(cpp_driver), "-o", str(cpp_binary),
        ])

        cpp_output = run([str(cpp_binary)], input_text=input_text)
        expected = records(cpp_output, parsed_cases)
        digest = golden_record(repo, scenario_path, scenario, cpp_output, len(parsed_cases))
        if not args.update_golden:
            golden = json.loads(golden_path.read_text())
            if golden != digest:
                differing = [key for key in digest if golden.get(key) != digest[key]]
                raise AssertionError(
                    f"C++ golden digest mismatch: {', '.join(differing)}; "
                    "review drift before --update-golden"
                )

        actual = records(run([str(rust_binary), "production"], input_text=input_text), parsed_cases)
        if difference := first_difference(expected, actual, parsed_cases):
            print(f"FAIL (production): {difference}")
            return 1

        # Negative controls exercise the same comparator against unmapped raw
        # retail KindOf bits passed directly into get_total_units_built_filtered
        # and into object recording methods.
        for control in ("raw-kindof-filter-no-remap", "raw-kindof-add-no-remap"):
            mutated = records(run([str(rust_binary), control], input_text=input_text), parsed_cases)
            if first_difference(expected, mutated, parsed_cases) is None:
                raise AssertionError(f"negative control {control!r} failed to detect mismatch")

    if args.update_golden:
        golden_path.parent.mkdir(parents=True, exist_ok=True)
        golden_path.write_text(json.dumps(digest, indent=2) + "\n")
        print(f"Updated C++ golden digest: {golden_path}")

    print(
        f"PASS: {len(parsed_cases)} C++/Rust cases ({total_snapshots} snapshots, "
        f"{len(queries)} KindOf filter queries each); counters, calculateScore, "
        "and filtered built counts match; negative controls detected"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
