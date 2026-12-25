//! Limits on decoding a Candid message: call arguments, replies and
//! `ic.candid_decode` all go through `decode` here.
//!
//! Two limits apply. candid's quotas bound the work of its decoder. And
//! `check_shape` reads the type table and walks the values before candid
//! does: on wasm, candid's recursion check is compiled out, so a value
//! nested about 1,250 levels deep would overflow the canister's stack, a
//! trap no caller can catch. The walk refuses deep nesting, large type
//! tables, very long numbers and more work than the quota, before any of
//! it is decoded.

use candid::de::DecoderConfig;
use candid::types::{Type, TypeEnv};
use candid::IDLArgs;

/// Nesting deeper than this is refused; the canister's stack holds about
/// 1,250 levels, and honest data (ICRC-3 blocks, say) nests about 12.
const MAX_DEPTH: usize = 256;
/// Types per message; candid allows 10,000, which take 3 B instructions to parse.
const MAX_TYPES: u64 = 1_000;
/// Bytes of type table per message.
const MAX_TYPE_TABLE_BYTES: usize = 64 * 1024;
/// Bytes of one nat or int. candid decodes these in time that grows with
/// the square of their length, while its quota counts them once. 2,048
/// bytes hold more than the 4,300 digits Python makes an int from.
const MAX_INTEGER_BYTES: usize = 2_048;
/// Bytes of all the long nats and ints of a message together: a message
/// of numbers of 2,048 bytes each would otherwise cost 33 B instructions.
/// Balances, amounts and indexes are far shorter than LONG_INTEGER_BYTES.
const MAX_LONG_INTEGER_BYTES: usize = 64 * 1024;
const LONG_INTEGER_BYTES: usize = 64;

/// The work a message of `message_len` bytes may ask for, in candid's cost
/// units.
///
/// Every message is decoded to IDLValue, which candid charges in full on the
/// skipping quota (and 50 times over on the decoding quota). Honest
/// encodings cost 1 to 19 units per byte; zero-size elements such as
/// `vec null` cost units without bytes. So a message may ask for 20 units
/// per byte, at least 10,000 and at most 12 million: every 2 MiB message of
/// up to 5.7 units per byte passes, and a few bytes cannot ask for much.
fn quota(message_len: usize) -> usize {
    message_len.saturating_mul(20).clamp(10_000, 12_000_000)
}

fn decoder_config(message_len: usize) -> DecoderConfig {
    let quota = quota(message_len);
    let mut config = DecoderConfig::new();
    config.set_skipping_quota(quota);
    config.set_decoding_quota(quota.saturating_mul(50));
    config.set_max_type_len(MAX_TYPES as usize);
    config
}

/// Decode a message as IDLValues, within the limits.
pub fn decode(bytes: &[u8]) -> Result<IDLArgs, String> {
    check_shape(bytes)?;
    IDLArgs::from_bytes_with_config(bytes, &decoder_config(bytes.len())).map_err(candid_error)
}

/// Decode a message as IDLValues of the given types, within the limits.
pub fn decode_with_types(bytes: &[u8], env: &TypeEnv, types: &[Type]) -> Result<IDLArgs, String> {
    check_shape(bytes)?;
    IDLArgs::from_bytes_with_types_with_config(bytes, env, types, &decoder_config(bytes.len())).map_err(candid_error)
}

/// Where a developer who meets a limit can read why it is there.
const SEE_DOCS: &str = "see docs/CANDID_DECODING_LIMITS.md in basilisk";

fn over_limit(reason: String) -> String {
    format!("{} ({})", reason, SEE_DOCS)
}

/// candid's error with its causes, the quota among them.
fn candid_error(e: candid::Error) -> String {
    let message = format!("{:#}", e);
    if message.contains("cost exceeds the limit") {
        over_limit(message)
    } else {
        message
    }
}

/// Refuse a message whose type table or values exceed the limits above.
///
/// Malformed input is refused too; candid would refuse it anyway.
fn check_shape(bytes: &[u8]) -> Result<(), String> {
    let mut input = Input { bytes, pos: 0 };
    if input.take(4)? != b"DIDL" {
        return Err("not a Candid message".to_string());
    }
    let table = read_type_table(&mut input)?;
    let arg_count = input.leb()?;
    let mut arg_types = Vec::new();
    for _ in 0..arg_count {
        arg_types.push(input.type_ref(table.len())?);
    }
    let long_numbers_possible = bytes.len() > MAX_INTEGER_BYTES && mentions_nat_or_int(&table, &arg_types);
    if types_bound_depth(&table, &arg_types) && !long_numbers_possible {
        return Ok(());
    }
    let walk = Walk { zero_size: zero_size_entries(&table), table };
    let mut budget = Budget { values: quota(bytes.len()), long_integer_bytes: MAX_LONG_INTEGER_BYTES };
    for t in arg_types {
        walk.value(&mut input, t, 0, &mut budget)?;
    }
    Ok(())
}

/// A reference to a type: a primitive opcode (negative) or a table index.
type TypeRef = i64;

const NULL: TypeRef = -1;
const NAT: TypeRef = -3;
const INT: TypeRef = -4;
const NAT8: TypeRef = -5;
const RESERVED: TypeRef = -16;
const EMPTY: TypeRef = -17;
const PRINCIPAL: TypeRef = -24;

enum Entry {
    Opt(TypeRef),
    Vec(TypeRef),
    Record(Vec<TypeRef>),
    Variant(Vec<TypeRef>),
    Func,
    Service,
    Future,
}

/// Read the type table, refusing one of more than MAX_TYPES entries or
/// MAX_TYPE_TABLE_BYTES bytes.
fn read_type_table(input: &mut Input) -> Result<Vec<Entry>, String> {
    // Read from a view that ends at the byte limit, so that no count in the
    // table can make it read further.
    let end = input.bytes.len().min(input.pos + MAX_TYPE_TABLE_BYTES);
    let mut view = Input { bytes: &input.bytes[..end], pos: input.pos };
    let table = read_entries(&mut view).map_err(|e| {
        if e == ENDS_EARLY && end < input.bytes.len() {
            over_limit(format!("Candid type table is larger than {} bytes", MAX_TYPE_TABLE_BYTES))
        } else {
            e
        }
    })?;
    input.pos = view.pos;
    Ok(table)
}

fn read_entries(input: &mut Input) -> Result<Vec<Entry>, String> {
    let count = input.leb()?;
    if count > MAX_TYPES {
        return Err(over_limit(format!("Candid message has {} types, more than {}", count, MAX_TYPES)));
    }
    let len = count as usize;
    let mut table = Vec::with_capacity(len);
    for _ in 0..count {
        let entry = match input.sleb()? {
            -18 => Entry::Opt(input.type_ref(len)?),
            -19 => Entry::Vec(input.type_ref(len)?),
            -20 => Entry::Record(read_fields(input, len)?),
            -21 => Entry::Variant(read_fields(input, len)?),
            -22 => {
                for _ in 0..2 {
                    // arguments, then results
                    for _ in 0..input.leb()? {
                        input.type_ref(len)?;
                    }
                }
                let annotations = input.byte()?;
                input.take(annotations as usize)?;
                Entry::Func
            }
            -23 => {
                for _ in 0..input.leb()? {
                    let name_len = input.length()?;
                    input.take(name_len)?;
                    input.type_ref(len)?;
                }
                Entry::Service
            }
            opcode if opcode < -24 => {
                let blob_len = input.length()?;
                input.take(blob_len)?;
                Entry::Future
            }
            opcode => return Err(format!("unknown Candid type opcode {}", opcode)),
        };
        table.push(entry);
    }
    Ok(table)
}

fn read_fields(input: &mut Input, table_len: usize) -> Result<Vec<TypeRef>, String> {
    let mut fields = Vec::new();
    for _ in 0..input.leb()? {
        input.leb()?; // field id
        fields.push(input.type_ref(table_len)?);
    }
    Ok(fields)
}

/// Whether the types alone keep every value within MAX_DEPTH: no type
/// reachable from the arguments contains itself, and none nests deeper.
/// Then the values need no walk.
fn types_bound_depth(table: &[Entry], roots: &[TypeRef]) -> bool {
    const UNSEEN: usize = usize::MAX;
    const OPEN: usize = usize::MAX - 1;
    // depth[i]: the deepest a value of entry i nests, once known.
    let mut depth = vec![UNSEEN; table.len()];
    for &root in roots.iter().filter(|&&r| r >= 0) {
        if depth[root as usize] != UNSEEN {
            continue;
        }
        depth[root as usize] = OPEN;
        // Depth-first, with its own stack: (entry, next child to look at).
        let mut stack = vec![(root as usize, 0usize)];
        while let Some(top) = stack.last_mut() {
            let (node, next) = (top.0, top.1);
            let children = children(&table[node]);
            if let Some(&child) = children.get(next) {
                top.1 += 1;
                if child >= 0 {
                    match depth[child as usize] {
                        OPEN => return false, // a type that contains itself
                        UNSEEN => {
                            depth[child as usize] = OPEN;
                            stack.push((child as usize, 0));
                        }
                        _ => {}
                    }
                }
            } else {
                let deepest_child = children.iter().filter(|&&c| c >= 0).map(|&c| depth[c as usize]).max();
                let d = 1 + deepest_child.unwrap_or(0);
                if d > MAX_DEPTH {
                    return false;
                }
                depth[node] = d;
                stack.pop();
            }
        }
    }
    true
}

/// Whether any type of the message is nat or int.
fn mentions_nat_or_int(table: &[Entry], arg_types: &[TypeRef]) -> bool {
    let is_integer = |t: &TypeRef| *t == NAT || *t == INT;
    arg_types.iter().any(is_integer) || table.iter().any(|entry| children(entry).iter().any(is_integer))
}

fn children(entry: &Entry) -> &[TypeRef] {
    match entry {
        Entry::Opt(inner) | Entry::Vec(inner) => std::slice::from_ref(inner),
        Entry::Record(fields) | Entry::Variant(fields) => fields,
        Entry::Func | Entry::Service | Entry::Future => &[],
    }
}

/// Which entries have values of no bytes: records of nothing but null,
/// reserved and such records. A record that contains itself counts as one
/// too; walking its value then stops at the depth limit.
fn zero_size_entries(table: &[Entry]) -> Vec<bool> {
    // Start from "every record takes no bytes", then take that back for each
    // record that holds a byte, and for every record that holds one of those.
    let mut zero: Vec<bool> = table.iter().map(|e| matches!(e, Entry::Record(_))).collect();
    let mut holders: Vec<Vec<usize>> = vec![Vec::new(); table.len()];
    for (i, entry) in table.iter().enumerate() {
        if let Entry::Record(fields) = entry {
            for &f in fields {
                match f {
                    NULL | RESERVED => {}
                    f if f >= 0 => holders[f as usize].push(i),
                    _ => zero[i] = false,
                }
            }
        }
    }
    let mut sized: Vec<usize> = (0..table.len()).filter(|&i| !zero[i]).collect();
    while let Some(i) = sized.pop() {
        for &h in &holders[i] {
            if zero[h] {
                zero[h] = false;
                sized.push(h);
            }
        }
    }
    zero
}

struct Walk {
    table: Vec<Entry>,
    zero_size: Vec<bool>,
}

/// What a message's values may still take.
struct Budget {
    /// Values to visit; candid charges at least one unit per value.
    values: usize,
    /// Bytes of nats and ints longer than LONG_INTEGER_BYTES.
    long_integer_bytes: usize,
}

impl Walk {
    fn is_zero_size(&self, t: TypeRef) -> bool {
        match t {
            NULL | RESERVED => true,
            t if t >= 0 => self.zero_size[t as usize],
            _ => false,
        }
    }

    fn value(&self, input: &mut Input, t: TypeRef, depth: usize, budget: &mut Budget) -> Result<(), String> {
        if depth > MAX_DEPTH {
            return Err(over_limit(format!("Candid value nests deeper than {} levels", MAX_DEPTH)));
        }
        if budget.values == 0 {
            return Err(over_limit("Decoding cost exceeds the limit".to_string()));
        }
        budget.values -= 1;
        if t < 0 {
            return primitive(input, t, budget);
        }
        match &self.table[t as usize] {
            Entry::Opt(inner) => {
                match input.byte()? {
                    0 => Ok(()),
                    1 => self.value(input, *inner, depth + 1, budget),
                    _ => Err("invalid opt tag".to_string()),
                }
            }
            Entry::Vec(inner) => {
                let inner = *inner;
                let n = input.length()?;
                if n == 0 {
                    Ok(())
                } else if inner == NAT8 {
                    input.take(n).map(|_| ())
                } else if self.is_zero_size(inner) {
                    // Its elements are all alike and take no bytes: one shows their depth.
                    self.value(input, inner, depth + 1, budget)
                } else if n > input.remaining() {
                    Err("vec is longer than the message".to_string())
                } else {
                    for _ in 0..n {
                        self.value(input, inner, depth + 1, budget)?;
                    }
                    Ok(())
                }
            }
            Entry::Record(fields) => {
                for &f in fields {
                    self.value(input, f, depth + 1, budget)?;
                }
                Ok(())
            }
            Entry::Variant(cases) => {
                let index = input.length()?;
                let case = *cases.get(index).ok_or("variant index out of range")?;
                self.value(input, case, depth + 1, budget)
            }
            Entry::Func => {
                if input.byte()? != 1 {
                    return Err("opaque func reference".to_string());
                }
                principal(input)?;
                let method_len = input.length()?;
                input.take(method_len).map(|_| ())
            }
            Entry::Service => principal(input),
            Entry::Future => {
                let len = input.length()?;
                input.leb()?; // references
                input.take(len).map(|_| ())
            }
        }
    }
}

fn primitive(input: &mut Input, t: TypeRef, budget: &mut Budget) -> Result<(), String> {
    let size = match t {
        NULL | RESERVED => 0,
        -2 | NAT8 | -9 => 1,   // bool, nat8, int8
        -6 | -10 => 2,         // nat16, int16
        -7 | -11 | -13 => 4,   // nat32, int32, float32
        -8 | -12 | -14 => 8,   // nat64, int64, float64
        NAT | INT => return integer(input, budget),
        -15 => input.length()?, // text
        PRINCIPAL => return principal(input),
        EMPTY => return Err("a value of type empty".to_string()),
        _ => return Err(format!("unknown Candid type opcode {}", t)),
    };
    input.take(size).map(|_| ())
}

/// A nat or int, within MAX_INTEGER_BYTES and the message's budget for long ones.
fn integer(input: &mut Input, budget: &mut Budget) -> Result<(), String> {
    let len = input.skip_leb(MAX_INTEGER_BYTES)?;
    if len > LONG_INTEGER_BYTES {
        budget.long_integer_bytes = budget.long_integer_bytes.checked_sub(len).ok_or_else(|| {
            over_limit(format!("Candid nats and ints longer than {} bytes take more than {} bytes together", LONG_INTEGER_BYTES, MAX_LONG_INTEGER_BYTES))
        })?;
    }
    Ok(())
}

fn principal(input: &mut Input) -> Result<(), String> {
    if input.byte()? != 1 {
        return Err("opaque principal reference".to_string());
    }
    let len = input.length()?;
    if len > 29 {
        return Err("principal is longer than 29 bytes".to_string());
    }
    input.take(len).map(|_| ())
}

const ENDS_EARLY: &str = "Candid message ends early";

struct Input<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Input<'a> {
    fn remaining(&self) -> usize {
        self.bytes.len() - self.pos
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if n > self.remaining() {
            return Err(ENDS_EARLY.to_string());
        }
        let taken = &self.bytes[self.pos..self.pos + n];
        self.pos += n;
        Ok(taken)
    }

    fn byte(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn leb(&mut self) -> Result<u64, String> {
        let mut value: u64 = 0;
        for shift in (0..64).step_by(7) {
            let byte = self.byte()?;
            value |= ((byte & 0x7f) as u64) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err("LEB128 number out of range".to_string())
    }

    fn sleb(&mut self) -> Result<i64, String> {
        let mut value: i64 = 0;
        for shift in (0..64).step_by(7) {
            let byte = self.byte()?;
            value |= ((byte & 0x7f) as i64) << shift;
            if byte & 0x80 == 0 {
                if shift + 7 < 64 && byte & 0x40 != 0 {
                    value |= -1i64 << (shift + 7);
                }
                return Ok(value);
            }
        }
        Err("LEB128 number out of range".to_string())
    }

    /// A length or index, which must fit in usize.
    fn length(&mut self) -> Result<usize, String> {
        usize::try_from(self.leb()?).map_err(|_| "length out of range".to_string())
    }

    /// A nat or int of at most `max_bytes` bytes; returns its length.
    fn skip_leb(&mut self, max_bytes: usize) -> Result<usize, String> {
        for len in 1..=max_bytes {
            if self.byte()? & 0x80 == 0 {
                return Ok(len);
            }
        }
        Err(over_limit(format!("Candid nat or int is longer than {} bytes", max_bytes)))
    }

    fn type_ref(&mut self, table_len: usize) -> Result<TypeRef, String> {
        let t = self.sleb()?;
        let known = if t >= 0 { (t as u64) < table_len as u64 } else { t >= EMPTY || t == PRINCIPAL };
        if known {
            Ok(t)
        } else {
            Err(format!("unknown Candid type {}", t))
        }
    }
}
