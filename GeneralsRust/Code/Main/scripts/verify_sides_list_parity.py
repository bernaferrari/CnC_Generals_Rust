#!/usr/bin/env python3
"""Compare original C++ and production Rust SidesList core behavior.

The C++ executable compiles the unmodified SidesList.cpp and SidesList.h with
minimal PreRTS/Dict/GameMemory/GameType/GameCommon/Snapshot/WellKnownKeys stubs
(matching AsciiString::startsWith, AsciiString::nextToken, and
UnicodeString::translate from the original sources) and abort-on-call stubs for
unused chunk-IO/Xfer/ScriptList/AISideBuildList/INI boundaries. The Rust
executable compiles the unmodified sides.rs, dict.rs, ascii_string.rs, and
build_list/mod.rs modules directly via rustc (no cargo), with minimal stubs for
glam, log, and unused chunk-IO/scripting/NameKeyNamespace boundaries.

Compares remove_side, remove_team, add_side (including MAX_PLAYER_COUNT cap),
add_team (including TEAM_ALLOC_CHUNK growth), find_side, find_team,
add_player_by_template, validate_sides (neutral player,
default teams, owner/singleton repair, allies/enemies filtering, duplicate
side/team names, bad/self owners), empty_sides, empty_teams, clear, and reset.
Removal uses the guarded operation from skirmish preparation. The default-team
probe combines the prefix parser used in validate_sides with find_side_info.

This is bounded host-compiler evidence for the core container/validation logic;
it does not verify ParseSidesDataChunk, WriteSidesDataChunk,
prepareForMP_or_Skirmish, Xfer, BuildListInfo::parseStructure, or negative
signed C++ remove indices (Rust takes usize).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import subprocess
import tempfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[4]
CPP_SOURCE = "GeneralsMD/Code/GameEngine/Source/GameLogic/Map/SidesList.cpp"
CPP_INCLUDE = "GeneralsMD/Code/GameEngine/Include"
CPP_HEADER = "GeneralsMD/Code/GameEngine/Include/GameLogic/SidesList.h"
RUST_SOURCE = "GeneralsRust/Code/GameEngine/Sim/src/sides.rs"
RUST_DICT = "GeneralsRust/Code/GameEngine/Common/src/common/dict.rs"
RUST_ASCII_STRING = "GeneralsRust/Code/GameEngine/Common/src/common/ascii_string.rs"
RUST_BUILD_LIST = "GeneralsRust/Code/GameEngine/Sim/src/build_list/mod.rs"
DEFAULT_SCENARIO = "parity_scenarios/sides_list.v1.json"
DEFAULT_GOLDEN = "parity_golden/sides_list_cpp.v1.json"

MAX_PLAYER_COUNT = 16
DICT_KEYS = (
    ("playerName", "ascii"),
    ("playerIsHuman", "bool"),
    ("playerDisplayName", "unicode"),
    ("playerFaction", "ascii"),
    ("playerAllies", "ascii"),
    ("playerEnemies", "ascii"),
    ("teamName", "ascii"),
    ("teamOwner", "ascii"),
    ("teamIsSingleton", "bool"),
)
KEY_TYPES = dict(DICT_KEYS)

PRE_RTS_STUB = r'''#pragma once

#include <cctype>
#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <string>

using Byte = std::int8_t;
using UnsignedByte = std::uint8_t;
using Int = std::int32_t;
using UnsignedInt = std::uint32_t;
using Bool = bool;
using Real = float;
using WideChar = wchar_t;

#ifndef TRUE
#define TRUE true
#endif
#ifndef FALSE
#define FALSE false
#endif

#define NEW new
#define newInstance(T) new T
#define DEBUG_CRASH(x) ((void)0)
#define DEBUG_ASSERTCRASH(cond, x) ((void)0)
#define DEBUG_ASSERTLOG(cond, x) ((void)0)
#define DEBUG_LOG(x) ((void)0)

struct Coord2D {
    Real x = 0.0f;
    Real y = 0.0f;
};

struct Coord3D {
    Real x = 0.0f;
    Real y = 0.0f;
    Real z = 0.0f;
    void zero() { x = 0.0f; y = 0.0f; z = 0.0f; }
};

class AsciiString {
public:
    static const AsciiString TheEmptyString;

    AsciiString() = default;
    AsciiString(const char* s) : m_data(s ? s : "") {}

    void clear() { m_data.clear(); }
    void set(const char* s) { m_data = s ? s : ""; }
    void set(const AsciiString& s) { m_data = s.m_data; }
    void concat(const char* s) { if (s) m_data += s; }
    void concat(const AsciiString& s) { m_data += s.m_data; }
    const char* str() const { return m_data.c_str(); }
    Bool isEmpty() const { return m_data.empty(); }
    Int getLength() const { return static_cast<Int>(m_data.size()); }
    char getCharAt(Int i) const { return m_data[static_cast<std::size_t>(i)]; }

    // Matches GeneralsMD/Code/GameEngine/Source/Common/System/AsciiString.cpp:274-285.
    Bool startsWith(const char* p) const {
        if (*p == 0) return true;
        std::size_t lenThat = std::strlen(p);
        if (m_data.size() < lenThat) return false;
        return std::strncmp(m_data.c_str(), p, lenThat) == 0;
    }

    // Matches GeneralsMD/Code/GameEngine/Source/Common/System/AsciiString.cpp:336-364.
    Bool nextToken(AsciiString* tok, const char* seps = nullptr) {
        if (isEmpty() || tok == this) return false;
        if (!seps) seps = " \n\r\t";
        const char* p = m_data.c_str();
        while (*p && std::strchr(seps, *p) != nullptr) ++p;
        const char* start = p;
        while (*p && std::strchr(seps, *p) == nullptr) ++p;
        const char* end = p;
        if (end > start) {
            tok->m_data.assign(start, static_cast<std::size_t>(end - start));
            std::string rest(end);
            m_data.swap(rest);
            return true;
        }
        clear();
        tok->clear();
        return false;
    }

    Bool operator==(const AsciiString& rhs) const { return m_data == rhs.m_data; }
    Bool operator!=(const AsciiString& rhs) const { return m_data != rhs.m_data; }
    Bool operator==(const char* rhs) const { return m_data == (rhs ? rhs : ""); }
    Bool operator!=(const char* rhs) const { return !(*this == rhs); }

private:
    std::string m_data;
};

class UnicodeString {
public:
    static const UnicodeString TheEmptyString;

    UnicodeString() = default;
    UnicodeString(const WideChar* s) : m_data(s ? s : L"") {}
    UnicodeString& operator=(const WideChar* s) { m_data = s ? s : L""; return *this; }

    void clear() { m_data.clear(); }
    const WideChar* str() const { return m_data.c_str(); }

    // Matches GeneralsMD/Code/GameEngine/Source/Common/System/UnicodeString.cpp:168-177.
    void translate(const AsciiString& src) {
        clear();
        Int len = src.getLength();
        for (Int i = 0; i < len; ++i) {
            m_data.push_back(static_cast<WideChar>(static_cast<unsigned char>(src.getCharAt(i))));
        }
    }

private:
    std::wstring m_data;
};

class SubsystemInterface {
public:
    virtual ~SubsystemInterface() = default;
    virtual void init() = 0;
    virtual void reset() = 0;
    virtual void update() = 0;
};

class INI;
struct FieldParse {
    const char* keyword;
    void (*parse)(INI*, void*, void*, const void*);
    const void* userData;
    std::size_t offset;
};

class INI {
public:
    const char* getNextToken() { std::abort(); }
    void initFromINI(void*, const FieldParse*) { std::abort(); }
    static void parseAsciiString(INI*, void*, void*, const void*) { std::abort(); }
    static void parseCoord2D(INI*, void*, void*, const void*) { std::abort(); }
    static void parseInt(INI*, void*, void*, const void*) { std::abort(); }
    static void parseAngleReal(INI*, void*, void*, const void*) { std::abort(); }
    static void parseBool(INI*, void*, void*, const void*) { std::abort(); }
};
'''

GAME_COMMON_STUB = r'''#pragma once
enum {
    MAX_PLAYER_COUNT = 16
};
'''

GAME_TYPE_STUB = r'''#pragma once
#include "PreRTS.h"
#include "Common/GameCommon.h"
enum ObjectID : UnsignedInt {
    INVALID_ID = 0
};
'''

NAME_KEY_STUB = r'''#pragma once
#include "PreRTS.h"
enum NameKeyType : UnsignedInt {
    NAMEKEY_INVALID = 0
};
'''

DICT_STUB = r'''#pragma once
#include "PreRTS.h"
#include "Common/NameKeyGenerator.h"
#include <unordered_map>

class Dict {
public:
    enum DataType {
        DICT_NONE = -1,
        DICT_BOOL = 0,
        DICT_INT,
        DICT_REAL,
        DICT_ASCIISTRING,
        DICT_UNICODESTRING
    };

    void clear() { m_entries.clear(); }

    void setBool(NameKeyType key, Bool value) {
        Entry e;
        e.type = DICT_BOOL;
        e.b = value;
        m_entries[static_cast<UnsignedInt>(key)] = e;
    }

    Bool getBool(NameKeyType key, Bool* exists = nullptr) const {
        auto it = m_entries.find(static_cast<UnsignedInt>(key));
        if (it != m_entries.end() && it->second.type == DICT_BOOL) {
            if (exists) *exists = true;
            return it->second.b;
        }
        if (exists) *exists = false;
        return false;
    }

    void setAsciiString(NameKeyType key, const AsciiString& value) {
        Entry e;
        e.type = DICT_ASCIISTRING;
        e.a = value;
        m_entries[static_cast<UnsignedInt>(key)] = e;
    }

    AsciiString getAsciiString(NameKeyType key, Bool* exists = nullptr) const {
        auto it = m_entries.find(static_cast<UnsignedInt>(key));
        if (it != m_entries.end() && it->second.type == DICT_ASCIISTRING) {
            if (exists) *exists = true;
            return it->second.a;
        }
        if (exists) *exists = false;
        return AsciiString::TheEmptyString;
    }

    void setUnicodeString(NameKeyType key, const UnicodeString& value) {
        Entry e;
        e.type = DICT_UNICODESTRING;
        e.u = value;
        m_entries[static_cast<UnsignedInt>(key)] = e;
    }

    UnicodeString getUnicodeString(NameKeyType key, Bool* exists = nullptr) const {
        auto it = m_entries.find(static_cast<UnsignedInt>(key));
        if (it != m_entries.end() && it->second.type == DICT_UNICODESTRING) {
            if (exists) *exists = true;
            return it->second.u;
        }
        if (exists) *exists = false;
        return UnicodeString::TheEmptyString;
    }

private:
    struct Entry {
        DataType type = DICT_NONE;
        Bool b = false;
        AsciiString a;
        UnicodeString u;
    };
    std::unordered_map<UnsignedInt, Entry> m_entries;
};
'''

SNAPSHOT_STUB = r'''#pragma once
class Xfer;
class Snapshot {
public:
    virtual ~Snapshot() = default;
protected:
    virtual void crc(Xfer* xfer) = 0;
    virtual void xfer(Xfer* xfer) = 0;
    virtual void loadPostProcess() = 0;
};
'''

GAME_MEMORY_STUB = r'''#pragma once
class MemoryPoolObject {
public:
    virtual ~MemoryPoolObject() = default;
    // Matches real GameMemory.h:724-732 null-safe deleteInstance.
    void deleteInstance() {
        if (this) {
            delete this;
        }
    }
};
#define MEMORY_POOL_GLUE_WITH_USERLOOKUP_CREATE(ClassName, PoolName) \
protected: \
    virtual ~ClassName();
'''

STL_TYPEDEFS_STUB = "#pragma once\n"
PLAYER_TEMPLATE_STUB = "#pragma once\n"

GAME_STATE_STUB = r'''#pragma once
enum SaveCode {
    SC_INVALID_DATA = 1
};
'''

WELL_KNOWN_KEYS_STUB = r'''#pragma once
#include "Common/NameKeyGenerator.h"
extern const NameKeyType TheKey_playerName;
extern const NameKeyType TheKey_playerIsHuman;
extern const NameKeyType TheKey_playerDisplayName;
extern const NameKeyType TheKey_playerFaction;
extern const NameKeyType TheKey_playerAllies;
extern const NameKeyType TheKey_playerEnemies;
extern const NameKeyType TheKey_teamName;
extern const NameKeyType TheKey_teamOwner;
extern const NameKeyType TheKey_teamIsSingleton;
'''

# Compile-time-only stubs that abort immediately if any untested boundary is called.
DATA_CHUNK_STUB = r'''#pragma once
#include "PreRTS.h"
#include "Common/Dict.h"
#include <cstdlib>

struct DataChunkInfo {
    AsciiString label;
    DataChunkInfo* next = nullptr;
    Int version = 0;
};

class ChunkInputStream {
public:
    virtual ~ChunkInputStream() = default;
};

class CachedFileInputStream : public ChunkInputStream {
public:
    Bool open(const AsciiString&) { std::abort(); }
};

class DataChunkInput {
public:
    using ParserFn = Bool (*)(DataChunkInput&, DataChunkInfo*, void*);
    explicit DataChunkInput(ChunkInputStream*) { std::abort(); }
    Int readInt() { std::abort(); }
    Byte readByte() { std::abort(); }
    Real readReal() { std::abort(); }
    AsciiString readAsciiString() { std::abort(); }
    Dict readDict() { std::abort(); }
    void registerParser(const AsciiString&, const AsciiString&, ParserFn) { std::abort(); }
    Bool parse(void*) { std::abort(); }
    Bool atEndOfChunk() { std::abort(); }
};

class DataChunkOutput {
public:
    void openDataChunk(const char*, Int) { std::abort(); }
    void closeDataChunk() { std::abort(); }
    void writeInt(Int) { std::abort(); }
    void writeByte(Byte) { std::abort(); }
    void writeReal(Real) { std::abort(); }
    void writeAsciiString(const AsciiString&) { std::abort(); }
    void writeDict(const Dict&) { std::abort(); }
};
'''

XFER_STUB = r'''#pragma once
#include "PreRTS.h"
#include "Common/GameType.h"
#include <cstdlib>

using XferVersion = UnsignedByte;
class Snapshot;

class Xfer {
public:
    virtual ~Xfer() = default;
    void xferVersion(XferVersion*, XferVersion) { std::abort(); }
    void xferInt(Int*) { std::abort(); }
    void xferUnsignedInt(UnsignedInt*) { std::abort(); }
    void xferReal(Real*) { std::abort(); }
    void xferBool(Bool*) { std::abort(); }
    void xferAsciiString(AsciiString*) { std::abort(); }
    void xferCoord3D(Coord3D*) { std::abort(); }
    void xferCoord2D(Coord2D*) { std::abort(); }
    void xferObjectID(ObjectID*) { std::abort(); }
    void xferUser(void*, Int) { std::abort(); }
    void xferSnapshot(Snapshot*) { std::abort(); }
};
'''

AI_STUB = r'''#pragma once
#include <cstdlib>
class BuildListInfo;
class AISideBuildList {
public:
    void addInfo(BuildListInfo*) { std::abort(); }
};
'''

SCRIPTS_STUB = r'''#pragma once
#include "PreRTS.h"
#include "Common/Snapshot.h"
#include "Common/DataChunk.h"
#include <cstdlib>

class ScriptList : public Snapshot {
public:
    virtual ~ScriptList() = default;
    void deleteInstance() { std::abort(); }
    ScriptList* duplicate() { std::abort(); }
    void* getScript() { std::abort(); }
    void* getScriptGroup() { std::abort(); }
    static Bool ParseScriptsDataChunk(DataChunkInput&, DataChunkInfo*, void*) { std::abort(); }
    static Int getReadScripts(ScriptList**) { std::abort(); }
    static void WriteScriptsDataChunk(DataChunkOutput&, ScriptList**, Int) { std::abort(); }
protected:
    void crc(Xfer*) override { std::abort(); }
    void xfer(Xfer*) override { std::abort(); }
    void loadPostProcess() override { std::abort(); }
};
'''

CPP_DRIVER = r'''#include "PreRTS.h"
#include "Common/Dict.h"
#include "Common/WellKnownKeys.h"
#include "GameLogic/SidesList.h"

#include <cstdint>
#include <cstdlib>
#include <iostream>
#include <stdexcept>
#include <string>

const AsciiString AsciiString::TheEmptyString;
const UnicodeString UnicodeString::TheEmptyString;

const NameKeyType TheKey_playerName = static_cast<NameKeyType>(1);
const NameKeyType TheKey_playerIsHuman = static_cast<NameKeyType>(2);
const NameKeyType TheKey_playerDisplayName = static_cast<NameKeyType>(3);
const NameKeyType TheKey_playerFaction = static_cast<NameKeyType>(4);
const NameKeyType TheKey_playerAllies = static_cast<NameKeyType>(5);
const NameKeyType TheKey_playerEnemies = static_cast<NameKeyType>(6);
const NameKeyType TheKey_teamName = static_cast<NameKeyType>(7);
const NameKeyType TheKey_teamOwner = static_cast<NameKeyType>(8);
const NameKeyType TheKey_teamIsSingleton = static_cast<NameKeyType>(9);

static NameKeyType key_by_name(const std::string& name) {
    if (name == "playerName") return TheKey_playerName;
    if (name == "playerIsHuman") return TheKey_playerIsHuman;
    if (name == "playerDisplayName") return TheKey_playerDisplayName;
    if (name == "playerFaction") return TheKey_playerFaction;
    if (name == "playerAllies") return TheKey_playerAllies;
    if (name == "playerEnemies") return TheKey_playerEnemies;
    if (name == "teamName") return TheKey_teamName;
    if (name == "teamOwner") return TheKey_teamOwner;
    if (name == "teamIsSingleton") return TheKey_teamIsSingleton;
    throw std::runtime_error("unknown key: " + name);
}

static int hex_nibble(char ch) {
    if (ch >= '0' && ch <= '9') return ch - '0';
    if (ch >= 'a' && ch <= 'f') return ch - 'a' + 10;
    throw std::runtime_error("invalid hex character");
}

static std::string decode_token(const std::string& token) {
    if (token.empty() || token[0] != '=' || (token.size() - 1) % 2 != 0) {
        throw std::runtime_error("invalid encoded string token: " + token);
    }
    std::string out;
    out.reserve((token.size() - 1) / 2);
    for (std::size_t i = 1; i < token.size(); i += 2) {
        out.push_back(static_cast<char>((hex_nibble(token[i]) << 4) | hex_nibble(token[i + 1])));
    }
    return out;
}

static std::string encode_bytes(const std::string& s) {
    static constexpr char kHex[] = "0123456789abcdef";
    std::string out = "=";
    out.reserve(1 + s.size() * 2);
    for (unsigned char c : s) {
        out.push_back(kHex[c >> 4]);
        out.push_back(kHex[c & 0x0f]);
    }
    return out;
}

static std::string encode_wide_utf8(const WideChar* ws) {
    std::string utf8;
    for (const WideChar* p = ws; p && *p; ++p) {
        std::uint32_t cp = static_cast<std::uint32_t>(*p);
        if (cp < 0x80) {
            utf8.push_back(static_cast<char>(cp));
        } else if (cp < 0x800) {
            utf8.push_back(static_cast<char>(0xc0 | (cp >> 6)));
            utf8.push_back(static_cast<char>(0x80 | (cp & 0x3f)));
        } else if (cp < 0x10000) {
            utf8.push_back(static_cast<char>(0xe0 | (cp >> 12)));
            utf8.push_back(static_cast<char>(0x80 | ((cp >> 6) & 0x3f)));
            utf8.push_back(static_cast<char>(0x80 | (cp & 0x3f)));
        } else {
            utf8.push_back(static_cast<char>(0xf0 | (cp >> 18)));
            utf8.push_back(static_cast<char>(0x80 | ((cp >> 12) & 0x3f)));
            utf8.push_back(static_cast<char>(0x80 | ((cp >> 6) & 0x3f)));
            utf8.push_back(static_cast<char>(0x80 | (cp & 0x3f)));
        }
    }
    return encode_bytes(utf8);
}

static Dict read_dict() {
    Dict d;
    std::size_t count = 0;
    std::cin >> count;
    for (std::size_t i = 0; i < count; ++i) {
        std::string key, kind, val_tok;
        std::cin >> key >> kind >> val_tok;
        NameKeyType nk = key_by_name(key);
        if (kind == "ascii") {
            d.setAsciiString(nk, AsciiString(decode_token(val_tok).c_str()));
        } else if (kind == "bool") {
            d.setBool(nk, val_tok == "1");
        } else if (kind == "unicode") {
            UnicodeString us;
            us.translate(AsciiString(decode_token(val_tok).c_str()));
            d.setUnicodeString(nk, us);
        } else {
            throw std::runtime_error("unknown dict value type: " + kind);
        }
    }
    return d;
}

static void dump_state(SidesList& sl) {
    std::cout << "sides " << sl.getNumSides() << '\n';
    for (Int i = 0; i < sl.getNumSides(); ++i) {
        Dict* d = sl.getSideInfo(i)->getDict();
        std::cout << "side " << i
                  << ' ' << encode_bytes(d->getAsciiString(TheKey_playerName).str())
                  << ' ' << (d->getBool(TheKey_playerIsHuman) ? 1 : 0)
                  << ' ' << encode_wide_utf8(d->getUnicodeString(TheKey_playerDisplayName).str())
                  << ' ' << encode_bytes(d->getAsciiString(TheKey_playerFaction).str())
                  << ' ' << encode_bytes(d->getAsciiString(TheKey_playerAllies).str())
                  << ' ' << encode_bytes(d->getAsciiString(TheKey_playerEnemies).str())
                  << '\n';
    }
    std::cout << "teams " << sl.getNumTeams() << '\n';
    for (Int i = 0; i < sl.getNumTeams(); ++i) {
        Dict* d = sl.getTeamInfo(i)->getDict();
        std::cout << "team " << i
                  << ' ' << encode_bytes(d->getAsciiString(TheKey_teamName).str())
                  << ' ' << encode_bytes(d->getAsciiString(TheKey_teamOwner).str())
                  << ' ' << (d->getBool(TheKey_teamIsSingleton) ? 1 : 0)
                  << '\n';
    }
}

static void verify_negative_index_guards() {
    SidesList sl;
    Dict s0, s1, t0, t1;
    s0.setAsciiString(TheKey_playerName, "A");
    s1.setAsciiString(TheKey_playerName, "B");
    t0.setAsciiString(TheKey_teamName, "tA");
    t1.setAsciiString(TheKey_teamName, "tB");
    sl.addSide(&s0);
    sl.addSide(&s1);
    sl.addTeam(&t0);
    sl.addTeam(&t1);
    sl.removeSide(-1);
    sl.removeTeam(-1);
    if (sl.getNumSides() != 2 || sl.getNumTeams() != 2) {
        std::cerr << "C++ negative index guard failed\n";
        std::exit(2);
    }
}

int main() {
    verify_negative_index_guards();
    std::size_t case_count = 0;
    if (!(std::cin >> case_count)) {
        return 1;
    }
    for (std::size_t c = 0; c < case_count; ++c) {
        std::string case_name;
        std::size_t op_count = 0;
        std::cin >> case_name >> op_count;
        SidesList sl;
        std::cout << "case " << case_name << '\n';
        for (std::size_t o = 0; o < op_count; ++o) {
            std::string op;
            std::cin >> op;
            if (op == "add_side") {
                Dict d = read_dict();
                sl.addSide(&d);
                dump_state(sl);
            } else if (op == "add_team") {
                Dict d = read_dict();
                sl.addTeam(&d);
                dump_state(sl);
            } else if (op == "add_player_by_template") {
                std::string tok;
                std::cin >> tok;
                sl.addPlayerByTemplate(AsciiString(decode_token(tok).c_str()));
                dump_state(sl);
            } else if (op == "remove_side") {
                Int idx = 0;
                std::cin >> idx;
                sl.removeSide(idx);
                dump_state(sl);
            } else if (op == "remove_team") {
                Int idx = 0;
                std::cin >> idx;
                sl.removeTeam(idx);
                dump_state(sl);
            } else if (op == "empty_sides") {
                sl.emptySides();
                dump_state(sl);
            } else if (op == "empty_teams") {
                sl.emptyTeams();
                dump_state(sl);
            } else if (op == "clear") {
                sl.clear();
                dump_state(sl);
            } else if (op == "reset") {
                sl.reset();
                dump_state(sl);
            } else if (op == "find_side") {
                std::string tok;
                std::cin >> tok;
                Int idx = -1;
                SidesInfo* found = sl.findSideInfo(AsciiString(decode_token(tok).c_str()), &idx);
                std::cout << "find_side " << (found ? idx : -1) << '\n';
            } else if (op == "find_team") {
                std::string tok;
                std::cin >> tok;
                Int idx = -1;
                TeamsInfo* found = sl.findTeamInfo(AsciiString(decode_token(tok).c_str()), &idx);
                std::cout << "find_team " << (found ? idx : -1) << '\n';
            } else if (op == "is_player_default_team") {
                std::string tok;
                std::cin >> tok;
                Dict d;
                d.setAsciiString(TheKey_teamName, AsciiString(decode_token(tok).c_str()));
                TeamsInfo ti;
                ti.init(&d);
                std::cout << "is_player_default_team "
                          << (sl.isPlayerDefaultTeam(&ti) ? 1 : 0) << '\n';
            } else if (op == "validate_sides") {
                Bool mod = sl.validateSides();
                std::cout << "validate_sides " << (mod ? 1 : 0) << '\n';
                dump_state(sl);
            } else {
                throw std::runtime_error("unknown op: " + op);
            }
        }
        std::cout << "end\n";
    }
    return 0;
}
'''

RUST_LOG_LIB = r'''#[macro_export]
macro_rules! warn {
    ($($arg:tt)*) => {{ let _ = format_args!($($arg)*); }};
}
'''

RUST_GLAM_LIB = r'''#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}
impl Vec2 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}
impl Vec3 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0, z: 0.0 };
    pub fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
}
'''

RUST_GAME_ENGINE_LIB = r'''pub mod common {
    #[path = r#"__RUST_ASCII_STRING__"#]
    pub mod ascii_string;
    #[path = r#"__RUST_DICT__"#]
    pub mod dict;
    pub mod game_common {
        pub const MAX_PLAYER_COUNT: usize = 16;
    }
    pub mod name_key_generator {
        #[derive(Debug, Default)]
        pub struct NameKeyNamespace;
        impl NameKeyNamespace {
            pub fn name_to_key(&mut self, _name: &str) -> u32 {
                unreachable!("unexpected NameKeyNamespace call")
            }
        }
    }
    pub mod system {
        pub struct DataChunkInfo {
            pub version: u32,
            pub label: String,
        }
        pub struct DataChunkInput;
        impl DataChunkInput {
            pub fn with_namespace(
                _data: Vec<u8>,
                _ns: &mut super::name_key_generator::NameKeyNamespace,
            ) -> Self {
                unreachable!("unexpected DataChunkInput call")
            }
            pub fn read_int(&mut self) -> i32 {
                unreachable!("unexpected DataChunkInput call")
            }
            pub fn read_byte(&mut self) -> u8 {
                unreachable!("unexpected DataChunkInput call")
            }
            pub fn read_real(&mut self) -> f32 {
                unreachable!("unexpected DataChunkInput call")
            }
            pub fn read_ascii_string(&mut self) -> String {
                unreachable!("unexpected DataChunkInput call")
            }
            pub fn read_dict(&mut self) -> super::dict::Dict {
                unreachable!("unexpected DataChunkInput call")
            }
            pub fn intern_name(&mut self, _name: &str) -> u32 {
                unreachable!("unexpected DataChunkInput call")
            }
            pub fn register_parser(
                &mut self,
                _label: &str,
                _parent: &str,
                _parser: fn(&mut DataChunkInput, &DataChunkInfo, &mut dyn std::any::Any) -> bool,
            ) {
                unreachable!("unexpected DataChunkInput call")
            }
            pub fn parse(&mut self, _user_data: &mut dyn std::any::Any) -> bool {
                unreachable!("unexpected DataChunkInput call")
            }
            pub fn at_end_of_chunk(&self) -> bool {
                unreachable!("unexpected DataChunkInput call")
            }
        }
        pub struct DataChunkOutput;
        impl DataChunkOutput {
            pub fn open_data_chunk(&mut self, _name: &str, _version: u32) {
                unreachable!("unexpected DataChunkOutput call")
            }
            pub fn close_data_chunk(&mut self) {
                unreachable!("unexpected DataChunkOutput call")
            }
            pub fn write_int(&mut self, _v: i32) {
                unreachable!("unexpected DataChunkOutput call")
            }
            pub fn write_byte(&mut self, _v: u8) {
                unreachable!("unexpected DataChunkOutput call")
            }
            pub fn write_real(&mut self, _v: f32) {
                unreachable!("unexpected DataChunkOutput call")
            }
            pub fn write_ascii_string(&mut self, _v: &str) {
                unreachable!("unexpected DataChunkOutput call")
            }
            pub fn write_dict(&mut self, _v: &super::dict::Dict) {
                unreachable!("unexpected DataChunkOutput call")
            }
        }
    }
}
'''

RUST_DRIVER = r'''#[path = r#"__RUST_BUILD_LIST__"#]
mod build_list;

mod scripting {
    pub mod program {
        #[derive(Debug, Clone, Default)]
        pub struct ScriptList;
        impl ScriptList {
            pub fn get_script(&self) -> Option<()> {
                unreachable!("unexpected ScriptList call")
            }
            pub fn get_script_group(&self) -> Option<()> {
                unreachable!("unexpected ScriptList call")
            }
        }
        pub struct ScriptTemplateLookup;
    }
    pub mod chunk_codec {
        use super::program::{ScriptList, ScriptTemplateLookup};
        use game_engine::common::system::{DataChunkInfo, DataChunkInput, DataChunkOutput};
        pub struct ScriptListReadInfo {
            pub lists: Vec<Box<ScriptList>>,
        }
        pub fn parse_player_scripts_list_chunk(
            _input: &mut DataChunkInput,
            _info: &DataChunkInfo,
            _user_data: &mut dyn std::any::Any,
        ) -> bool {
            unreachable!("unexpected parse_player_scripts_list_chunk call")
        }
        pub fn write_scripts_data_chunk(
            _output: &mut DataChunkOutput,
            _lists: &[Option<&ScriptList>],
            _templates: &ScriptTemplateLookup,
        ) {
            unreachable!("unexpected write_scripts_data_chunk call")
        }
    }
}

#[path = r#"__RUST_SIDES__"#]
mod sides;

use game_engine::common::ascii_string::AsciiString;
use game_engine::common::dict::Dict;
use sides::SidesList;
use std::io::{self, Read};

fn key_by_name(name: &str) -> u32 {
    match name {
        "playerName" => 1,
        "playerIsHuman" => 2,
        "playerDisplayName" => 3,
        "playerFaction" => 4,
        "playerAllies" => 5,
        "playerEnemies" => 6,
        "teamName" => 7,
        "teamOwner" => 8,
        "teamIsSingleton" => 9,
        other => panic!("unknown key: {other}"),
    }
}

fn hex_nibble(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        _ => panic!("invalid hex byte: {b}"),
    }
}

fn decode_token(token: &str) -> String {
    let raw = token.as_bytes();
    assert!(raw.first() == Some(&b'=') && (raw.len() - 1) % 2 == 0, "bad token: {token}");
    let mut out = Vec::with_capacity((raw.len() - 1) / 2);
    for pair in raw[1..].chunks_exact(2) {
        out.push((hex_nibble(pair[0]) << 4) | hex_nibble(pair[1]));
    }
    String::from_utf8(out).expect("valid utf8")
}

fn encode_bytes(s: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(1 + s.len() * 2);
    out.push('=');
    for &b in s.as_bytes() {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn next<'a>(it: &mut impl Iterator<Item = &'a str>) -> &'a str {
    it.next().expect("unexpected end of input")
}

fn read_dict<'a>(it: &mut impl Iterator<Item = &'a str>) -> Dict {
    let count: usize = next(it).parse().unwrap();
    let mut d = Dict::new();
    for _ in 0..count {
        let key = key_by_name(next(it));
        let kind = next(it);
        let val = next(it);
        match kind {
            "ascii" => d.set_ascii_string(key, decode_token(val)),
            "bool" => d.set_bool(key, val == "1"),
            "unicode" => d.set_unicode_string(key, decode_token(val)),
            other => panic!("unknown dict value type: {other}"),
        }
    }
    d
}

fn dump_state(sl: &SidesList) {
    println!("sides {}", sl.get_num_sides());
    for i in 0..sl.get_num_sides() {
        let d = sl.get_side_info(i).unwrap().get_dict();
        println!(
            "side {i} {} {} {} {} {} {}",
            encode_bytes(&d.get_ascii_string(1)),
            u8::from(d.get_bool(2)),
            encode_bytes(&d.get_unicode_string(3)),
            encode_bytes(&d.get_ascii_string(4)),
            encode_bytes(&d.get_ascii_string(5)),
            encode_bytes(&d.get_ascii_string(6)),
        );
    }
    println!("teams {}", sl.get_num_teams());
    for i in 0..sl.get_num_teams() {
        let d = sl.get_team_info(i).unwrap().get_dict();
        println!(
            "team {i} {} {} {}",
            encode_bytes(&d.get_ascii_string(7)),
            encode_bytes(&d.get_ascii_string(8)),
            u8::from(d.get_bool(9)),
        );
    }
}

fn main() {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input).unwrap();
    let mut it = input.split_whitespace();
    let case_count: usize = next(&mut it).parse().unwrap();
    for _ in 0..case_count {
        let case_name = next(&mut it);
        let op_count: usize = next(&mut it).parse().unwrap();
        let mut sl = SidesList::new();
        println!("case {case_name}");
        for _ in 0..op_count {
            match next(&mut it) {
                "add_side" => {
                    let d = read_dict(&mut it);
                    sl.add_side(&d);
                    dump_state(&sl);
                }
                "add_team" => {
                    let d = read_dict(&mut it);
                    sl.add_team(&d);
                    dump_state(&sl);
                }
                "add_player_by_template" => {
                    let tmpl = AsciiString::from(decode_token(next(&mut it)).as_str());
                    sl.add_player_by_template(&tmpl, key_by_name);
                    dump_state(&sl);
                }
                "remove_side" => {
                    let idx: usize = next(&mut it).parse().unwrap();
                    sl.remove_side(idx);
                    dump_state(&sl);
                }
                "remove_team" => {
                    let idx: usize = next(&mut it).parse().unwrap();
                    sl.remove_team(idx);
                    dump_state(&sl);
                }
                "empty_sides" => {
                    sl.empty_sides();
                    dump_state(&sl);
                }
                "empty_teams" => {
                    sl.empty_teams();
                    dump_state(&sl);
                }
                "clear" => {
                    sl.clear();
                    dump_state(&sl);
                }
                "reset" => {
                    sl.reset();
                    dump_state(&sl);
                }
                "find_side" => {
                    let name = decode_token(next(&mut it));
                    let found = sl.find_side_info(&name, || key_by_name("playerName"));
                    println!("find_side {}", found.map_or(-1i32, |i| i as i32));
                }
                "find_team" => {
                    let name = decode_token(next(&mut it));
                    let found = sl.find_team_info(&name, || key_by_name("teamName"));
                    println!("find_team {}", found.map_or(-1i32, |i| i as i32));
                }
                "is_player_default_team" => {
                    let name = decode_token(next(&mut it));
                    let player = SidesList::default_team_player_name(&name)
                        .and_then(|owner| sl.find_side_info(owner, || key_by_name("playerName")));
                    println!("is_player_default_team {}", u8::from(player.is_some()));
                }
                "validate_sides" => {
                    let modified = sl.validate_sides(key_by_name);
                    println!("validate_sides {}", u8::from(modified));
                    dump_state(&sl);
                }
                other => panic!("unknown op: {other}"),
            }
        }
        println!("end");
    }
}
'''


def run(command: list[str], *, input_text: str | None = None) -> str:
    return subprocess.run(
        command, input=input_text, text=True, capture_output=True, check=True, timeout=60
    ).stdout


def encode_token(value: str) -> str:
    return "=" + value.encode("utf-8").hex()


def validate_dict(raw: object, label: str) -> list[tuple[str, str, str]]:
    if not isinstance(raw, dict):
        raise ValueError(f"{label} must be an object")
    entries: list[tuple[str, str, str]] = []
    for key, spec in raw.items():
        if key not in KEY_TYPES:
            raise ValueError(f"{label}: unknown key {key!r}")
        if not isinstance(spec, dict) or set(spec.keys()) != {"type", "value"}:
            raise ValueError(f"{label}.{key}: expected {{type, value}}")
        kind, value = spec["type"], spec["value"]
        if kind != KEY_TYPES[key]:
            raise ValueError(f"{label}.{key}: expected type {KEY_TYPES[key]!r}, got {kind!r}")
        if kind == "bool":
            if type(value) is not bool:
                raise ValueError(f"{label}.{key}: expected bool value")
            entries.append((key, kind, "1" if value else "0"))
        else:
            if not isinstance(value, str) or not value.isascii():
                raise ValueError(f"{label}.{key}: expected ASCII string value")
            entries.append((key, kind, encode_token(value)))
    return entries


def validate_cases(scenario: dict) -> list[dict]:
    if scenario.get("schema") != "generals.sides_list.scenario.v1":
        raise ValueError("unsupported sides_list scenario schema")
    if not isinstance(scenario.get("scenario"), str) or not scenario["scenario"]:
        raise ValueError("scenario must have a nonempty name")
    if scenario.get("max_player_count") != MAX_PLAYER_COUNT:
        raise ValueError(f"max_player_count must equal {MAX_PLAYER_COUNT}")
    raw_cases = scenario.get("cases")
    if not isinstance(raw_cases, list) or not raw_cases:
        raise ValueError("cases must be a nonempty array")

    parsed: list[dict] = []
    seen_names: set[str] = set()
    total_ops = 0
    for idx, case in enumerate(raw_cases):
        if not isinstance(case, dict):
            raise ValueError(f"case {idx} must be an object")
        name = case.get("name")
        if not isinstance(name, str) or not name or any(ch.isspace() for ch in name):
            raise ValueError(f"case {idx}: name must be nonempty with no whitespace")
        if name in seen_names:
            raise ValueError(f"duplicate case name: {name}")
        seen_names.add(name)
        raw_ops = case.get("ops")
        if not isinstance(raw_ops, list) or not raw_ops:
            raise ValueError(f"{name}: ops must be a nonempty array")
        ops: list[dict] = []
        for op_idx, entry in enumerate(raw_ops):
            if not isinstance(entry, dict):
                raise ValueError(f"{name}.ops[{op_idx}] must be an object")
            op = entry.get("op")
            label = f"{name}.ops[{op_idx}]"
            if op in ("add_side", "add_team"):
                ops.append({"op": op, "entries": validate_dict(entry.get("dict"), label)})
            elif op == "add_player_by_template":
                tmpl = entry.get("template")
                if not isinstance(tmpl, str) or not tmpl.isascii():
                    raise ValueError(f"{label}.template must be an ASCII string")
                ops.append({"op": op, "template": encode_token(tmpl)})
            elif op in ("remove_side", "remove_team"):
                index = entry.get("index")
                if type(index) is not int or index < 0:
                    raise ValueError(f"{label}.index must be a nonnegative integer")
                ops.append({"op": op, "index": index})
            elif op in ("empty_sides", "empty_teams", "clear", "reset", "validate_sides"):
                ops.append({"op": op})
            elif op in ("find_side", "find_team"):
                target = entry.get("name")
                if not isinstance(target, str) or not target.isascii():
                    raise ValueError(f"{label}.name must be an ASCII string")
                ops.append({"op": op, "name": encode_token(target)})
            elif op == "is_player_default_team":
                team_name = entry.get("team_name")
                if not isinstance(team_name, str) or not team_name.isascii():
                    raise ValueError(f"{label}.team_name must be an ASCII string")
                ops.append({"op": op, "team_name": encode_token(team_name)})
            else:
                raise ValueError(f"{label}: unsupported op {op!r}")
        total_ops += len(ops)
        parsed.append({"name": name, "ops": ops})

    if type(scenario.get("expected_cases")) is not int or scenario["expected_cases"] != len(parsed):
        raise ValueError("expected_cases does not match case count")
    if type(scenario.get("expected_ops")) is not int or scenario["expected_ops"] != total_ops:
        raise ValueError("expected_ops does not match total operation count")
    return parsed


def encode_input(parsed_cases: list[dict]) -> str:
    lines = [str(len(parsed_cases))]
    for case in parsed_cases:
        lines.append(f"{case['name']} {len(case['ops'])}")
        for op in case["ops"]:
            kind = op["op"]
            if kind in ("add_side", "add_team"):
                entries = op["entries"]
                parts = [kind, str(len(entries))]
                for key, val_type, val in entries:
                    parts.extend((key, val_type, val))
                lines.append(" ".join(parts))
            elif kind == "add_player_by_template":
                lines.append(f"{kind} {op['template']}")
            elif kind in ("remove_side", "remove_team"):
                lines.append(f"{kind} {op['index']}")
            elif kind in ("find_side", "find_team"):
                lines.append(f"{kind} {op['name']}")
            elif kind == "is_player_default_team":
                lines.append(f"{kind} {op['team_name']}")
            else:
                lines.append(kind)
    return "\n".join(lines) + "\n"


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def golden_record(
    repo: Path, scenario_path: Path, scenario: dict, output: str, count: int
) -> dict:
    return {
        "schema": "generals.sides_list.cpp_golden.v1",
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
                return (
                    f"case {case_idx} ({parsed_cases[case_idx]['name']}), "
                    f"record {line_idx}: C++={cpp!r}, Rust={rust!r}"
                )
    return None


def write_cpp_stubs(work: Path) -> None:
    (work / "Common").mkdir()
    (work / "GameLogic").mkdir()
    (work / "PreRTS.h").write_text(PRE_RTS_STUB)
    (work / "Common" / "GameCommon.h").write_text(GAME_COMMON_STUB)
    (work / "Common" / "GameType.h").write_text(GAME_TYPE_STUB)
    (work / "Common" / "NameKeyGenerator.h").write_text(NAME_KEY_STUB)
    (work / "Common" / "Dict.h").write_text(DICT_STUB)
    (work / "Common" / "Snapshot.h").write_text(SNAPSHOT_STUB)
    (work / "Common" / "GameMemory.h").write_text(GAME_MEMORY_STUB)
    (work / "Common" / "STLTypedefs.h").write_text(STL_TYPEDEFS_STUB)
    (work / "Common" / "PlayerTemplate.h").write_text(PLAYER_TEMPLATE_STUB)
    (work / "Common" / "GameState.h").write_text(GAME_STATE_STUB)
    (work / "Common" / "WellKnownKeys.h").write_text(WELL_KNOWN_KEYS_STUB)
    (work / "Common" / "DataChunk.h").write_text(DATA_CHUNK_STUB)
    (work / "Common" / "Xfer.h").write_text(XFER_STUB)
    (work / "GameLogic" / "AI.h").write_text(AI_STUB)
    (work / "GameLogic" / "Scripts.h").write_text(SCRIPTS_STUB)


def render_rust_driver(repo: Path, sides_path: Path) -> str:
    return (
        RUST_DRIVER.replace("__RUST_BUILD_LIST__", str(repo / RUST_BUILD_LIST))
        .replace("__RUST_SIDES__", str(sides_path))
    )


def build_rust_deps(rustc: str, repo: Path, work: Path) -> list[str]:
    log_rs = work / "log_lib.rs"
    log_rlib = work / "liblog.rlib"
    log_rs.write_text(RUST_LOG_LIB)
    run([rustc, "--edition=2024", "--crate-name=log", "--crate-type=lib",
         str(log_rs), "-o", str(log_rlib)])

    glam_rs = work / "glam_lib.rs"
    glam_rlib = work / "libglam.rlib"
    glam_rs.write_text(RUST_GLAM_LIB)
    run([rustc, "--edition=2024", "--crate-name=glam", "--crate-type=lib",
         str(glam_rs), "-o", str(glam_rlib)])

    ge_rs = work / "game_engine_lib.rs"
    ge_rlib = work / "libgame_engine.rlib"
    ge_rs.write_text(
        RUST_GAME_ENGINE_LIB.replace("__RUST_ASCII_STRING__", str(repo / RUST_ASCII_STRING))
        .replace("__RUST_DICT__", str(repo / RUST_DICT))
    )
    run([rustc, "--edition=2024", "-A", "dead_code", "--crate-name=game_engine",
         "--crate-type=lib", "--extern", f"log={log_rlib}",
         str(ge_rs), "-o", str(ge_rlib)])

    return [
        "-L", f"dependency={work}",
        "--extern", f"log={log_rlib}",
        "--extern", f"glam={glam_rlib}",
        "--extern", f"game_engine={ge_rlib}",
    ]


def mutate_once(source: str, old: str, new: str, label: str) -> str:
    count = source.count(old)
    if count != 1:
        raise AssertionError(f"negative control {label!r} matched {count} sites (expected 1)")
    return source.replace(old, new, 1)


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
    parsed_cases = validate_cases(scenario)
    total_ops = sum(len(case["ops"]) for case in parsed_cases)
    input_text = encode_input(parsed_cases)
    rust_sides_path = repo / RUST_SOURCE
    rust_sides_text = rust_sides_path.read_text()

    with tempfile.TemporaryDirectory(prefix="generals-sides-list-") as temp:
        work = Path(temp)
        write_cpp_stubs(work)
        cpp_driver = work / "driver.cpp"
        cpp_driver.write_text(CPP_DRIVER)
        rust_driver = work / "driver.rs"
        rust_driver.write_text(render_rust_driver(repo, rust_sides_path))
        cpp_binary, rust_binary = work / "original", work / "ported"

        run([
            args.cxx,
            "-std=c++17",
            "-O0",
            "-fno-delete-null-pointer-checks",
            "-Wno-invalid-offsetof",
            "-I",
            str(work),
            "-I",
            str(repo / CPP_INCLUDE),
            str(repo / CPP_SOURCE),
            str(cpp_driver),
            "-o",
            str(cpp_binary),
        ])
        rust_externs = build_rust_deps(args.rustc, repo, work)
        run([
            args.rustc,
            "--edition=2024",
            "-A",
            "dead_code",
            *rust_externs,
            str(rust_driver),
            "-o",
            str(rust_binary),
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

        actual = records(run([str(rust_binary)], input_text=input_text), parsed_cases)
        if difference := first_difference(expected, actual, parsed_cases):
            print(f"FAIL (production): {difference}")
            return 1

        # Each temporary production mutation must change a recorded observation.
        controls = (
            (
                "drop-remove-side-guard",
                "if index >= self.sides.len() || self.sides.len() <= 1 {",
                "if index >= self.sides.len() {",
            ),
            (
                "wrong-default-team-prefix",
                'team_name.strip_prefix("team")',
                'team_name.strip_prefix("Team")',
            ),
            (
                "drop-remove-team-guard",
                "if index >= self.teams.len() || self.teams.len() <= 1 {",
                "if index >= self.teams.len() {",
            ),
        )
        for label, old, new in controls:
            mutated_sides = work / f"{label}.rs"
            mutated_sides.write_text(mutate_once(rust_sides_text, old, new, label))
            mutated_driver = work / f"{label}_driver.rs"
            mutated_driver.write_text(render_rust_driver(repo, mutated_sides))
            mutated_binary = work / label
            run([
                args.rustc,
                "--edition=2024",
                "-A",
                "dead_code",
                *rust_externs,
                str(mutated_driver),
                "-o",
                str(mutated_binary),
            ])
            mutated = records(run([str(mutated_binary)], input_text=input_text), parsed_cases)
            if first_difference(expected, mutated, parsed_cases) is None:
                raise AssertionError(f"negative control {label!r} failed to detect mismatch")

    if args.update_golden:
        golden_path.parent.mkdir(parents=True, exist_ok=True)
        golden_path.write_text(json.dumps(digest, indent=2) + "\n")
        print(f"Updated C++ golden digest: {golden_path}")

    print(
        f"Matched all {total_ops} operations in {len(parsed_cases)} cases. "
        f"Detected all {len(controls)} negative controls."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
