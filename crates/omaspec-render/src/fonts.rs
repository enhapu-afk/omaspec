//! The faces shipped with the program: Inter, which a diagram's words are
//! set in unless it names another ([`omaspec_uml::FACE`]), and Excalifont,
//! the handwriting face of a sketched diagram
//! ([ADR 0023](../../../docs/adr/0023-sketch-look.md)).
//!
//! Both are subsets (SIL Open Font License, `fonts/OFL.txt`, which covers
//! the two). They are loaded into the font database usvg draws with, and
//! written into an exported SVG as `@font-face`s, so a browser that has
//! never heard of a face still sets the words in it. The picture on screen
//! does not carry those bytes.
//!
//! Inter comes in four cuts. Each exported SVG subsets every cut its words
//! use down to the diagram's own characters as a compact WOFF face (2–4 KB
//! per cut instead of 21 KB), falling back to the bundled `.woff2` subset
//! only when an SVG snippet cannot be parsed as XML. Neither has Inter's
//! contextual alternates, which would draw `->` as an arrow: a diagram
//! shows what was written.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;
use std::sync::LazyLock;

use flate2::Compression;
use flate2::write::ZlibEncoder;
pub use omaspec_uml::{FACE, HAND_FONT};
use resvg::usvg;

const TTF: &[u8] = include_bytes!("../fonts/Excalifont-Regular.ttf");
const WOFF2: &[u8] = include_bytes!("../fonts/Excalifont-Regular.woff2");

/// A cut of Inter: whether it is bold and italic, the face drawn with and
/// the fallback `.woff2` subset.
struct Cut {
    bold: bool,
    italic: bool,
    subfamily: &'static str,
    ps_name: &'static str,
    ttf: &'static [u8],
    woff2: &'static [u8],
}

const CUTS: [Cut; 4] = [
    Cut {
        bold: false,
        italic: false,
        subfamily: "Regular",
        ps_name: "Inter-Regular",
        ttf: include_bytes!("../fonts/Inter-Regular.ttf"),
        woff2: include_bytes!("../fonts/Inter-Regular.woff2"),
    },
    Cut {
        bold: true,
        italic: false,
        subfamily: "Bold",
        ps_name: "Inter-Bold",
        ttf: include_bytes!("../fonts/Inter-Bold.ttf"),
        woff2: include_bytes!("../fonts/Inter-Bold.woff2"),
    },
    Cut {
        bold: false,
        italic: true,
        subfamily: "Italic",
        ps_name: "Inter-Italic",
        ttf: include_bytes!("../fonts/Inter-Italic.ttf"),
        woff2: include_bytes!("../fonts/Inter-Italic.woff2"),
    },
    Cut {
        bold: true,
        italic: true,
        subfamily: "Bold Italic",
        ps_name: "Inter-BoldItalic",
        ttf: include_bytes!("../fonts/Inter-BoldItalic.ttf"),
        woff2: include_bytes!("../fonts/Inter-BoldItalic.woff2"),
    },
];

/// Loads the faces into `fonts`, for the editor's raster and every export.
/// Called before the system's fonts are loaded: of two faces as fitting
/// the first one draws, so a picture is set in these cuts whether or not
/// an Inter is installed, and looks the same on every machine.
pub fn load(fonts: &mut usvg::fontdb::Database) {
    for cut in &CUTS {
        fonts.load_font_data(cut.ttf.to_vec());
    }
    fonts.load_font_data(TTF.to_vec());
}

/// `svg` with the faces its words ask for embedded, just inside its
/// `<svg>` tag: the handwriting face, and each cut of Inter that words
/// are set in, subsetted to the characters those words use.
pub fn embed(svg: &str) -> String {
    embed_with(svg, &[])
}

/// [`embed`], with the faces the words of `others` ask for as well:
/// pictures that stand in one page with `svg`, which carries the faces for
/// all of them.
pub fn embed_with(svg: &str, others: &[&str]) -> String {
    let all = || std::iter::once(svg).chain(others.iter().copied());
    let mut faces = String::new();
    let hand = format!("font-family=\"{HAND_FONT}\"");
    if all().any(|s| s.contains(&hand)) {
        faces.push_str(&HAND);
    }

    let mut per_cut: BTreeMap<(bool, bool), BTreeSet<char>> = BTreeMap::new();
    let mut xml_ok = true;
    for s in all() {
        match collect_cut_chars(s, &mut per_cut) {
            true => {}
            false => xml_ok = false,
        }
    }

    let mut used = Vec::new();
    for cut in all().flat_map(cuts) {
        if !used.contains(&cut) {
            used.push(cut);
        }
    }
    for (cut, fallback) in CUTS.iter().zip(INTER.iter()) {
        let key = (cut.bold, cut.italic);
        if !used.contains(&key) {
            continue;
        }
        let subset_rule = if xml_ok {
            per_cut
                .get(&key)
                .filter(|chars| !chars.is_empty())
                .and_then(|chars| subset_woff_rule(cut, chars))
        } else {
            None
        };
        match subset_rule {
            Some(rule) => faces.push_str(&rule),
            None => faces.push_str(fallback),
        }
    }
    if faces.is_empty() {
        return svg.to_owned();
    }
    // Past an XML declaration or a comment, at the root's own tag.
    let Some(end) = svg
        .find("<svg")
        .and_then(|open| svg[open..].find('>').map(|end| open + end))
    else {
        return svg.to_owned();
    };
    let mut out = String::with_capacity(svg.len() + faces.len() + 15);
    out.push_str(&svg[..=end]);
    out.push_str("<style>");
    out.push_str(&faces);
    out.push_str("</style>");
    out.push_str(&svg[end + 1..]);
    out
}

/// Collects the characters rendered in each `(bold, italic)` Inter cut of
/// `svg`. Returns `false` if `svg` is malformed XML.
fn collect_cut_chars(svg: &str, out: &mut BTreeMap<(bool, bool), BTreeSet<char>>) -> bool {
    if !svg.contains("<text") {
        return true;
    }
    let Ok(doc) = roxmltree::Document::parse(svg) else {
        return false;
    };
    for node in doc.descendants() {
        if !node.is_element() || node.tag_name().name() != "text" {
            continue;
        }
        let Some(family) = node.attribute("font-family") else {
            continue;
        };
        if !family_starts_with_inter(family) {
            continue;
        }
        let base_bold = is_bold(node.attribute("font-weight"));
        let base_italic = is_italic(node.attribute("font-style"));
        let mut saw_tspan = false;
        for child in node.children() {
            if child.is_element() && child.tag_name().name() == "tspan" {
                saw_tspan = true;
                if let Some(span_fam) = child.attribute("font-family")
                    && !family_starts_with_inter(span_fam)
                {
                    continue;
                }
                let bold = child
                    .attribute("font-weight")
                    .map_or(base_bold, |w| is_bold(Some(w)));
                let italic = child
                    .attribute("font-style")
                    .map_or(base_italic, |s| is_italic(Some(s)));
                let set = out.entry((bold, italic)).or_default();
                collect_text_descendants(child, set);
            } else if child.is_text()
                && !saw_tspan
                && let Some(t) = child.text()
            {
                out.entry((base_bold, base_italic))
                    .or_default()
                    .extend(t.chars());
            }
        }
    }
    true
}

fn collect_text_descendants(node: roxmltree::Node<'_, '_>, set: &mut BTreeSet<char>) {
    for child in node.children() {
        if child.is_text() {
            if let Some(t) = child.text() {
                set.extend(t.chars());
            }
        } else if child.is_element() {
            if let Some(span_fam) = child.attribute("font-family")
                && !family_starts_with_inter(span_fam)
            {
                continue;
            }
            collect_text_descendants(child, set);
        }
    }
}

fn family_starts_with_inter(family: &str) -> bool {
    family
        .split(',')
        .next()
        .map(|f| f.trim().trim_matches(['"', '\'']))
        .is_some_and(|f| f == FACE)
}

fn is_bold(weight: Option<&str>) -> bool {
    weight
        .is_some_and(|w| w.eq_ignore_ascii_case("bold") || w.parse::<u16>().is_ok_and(|n| n >= 600))
}

fn is_italic(style: Option<&str>) -> bool {
    style.is_some_and(|s| s.eq_ignore_ascii_case("italic") || s.eq_ignore_ascii_case("oblique"))
}

/// Subsets `cut.ttf` to `chars` and formats a WOFF 1.0 `@font-face` rule.
fn subset_woff_rule(cut: &Cut, chars: &BTreeSet<char>) -> Option<String> {
    let woff = subset_woff(cut, chars)?;
    Some(format!(
        "@font-face{{font-family:{FACE};font-weight:{};font-style:{};src:url(\"data:font/woff;base64,{}\") format(\"woff\");}}",
        if cut.bold { 700 } else { 400 },
        if cut.italic { "italic" } else { "normal" },
        base64(&woff)
    ))
}

fn subset_woff(cut: &Cut, chars: &BTreeSet<char>) -> Option<Vec<u8>> {
    use skrifa::MetadataProvider as _;
    let face = skrifa::FontRef::new(cut.ttf).ok()?;
    let charmap = face.charmap();
    let mut remapper = subsetter::GlyphRemapper::new();
    let mut mapped: Vec<(u32, u16)> = Vec::with_capacity(chars.len());
    for &ch in chars {
        if let Some(gid) = charmap.map(ch)
            && let Ok(gid_u16) = u16::try_from(gid.to_u32())
        {
            let new_gid = remapper.remap(gid_u16);
            mapped.push((u32::from(ch), new_gid));
        }
    }
    if mapped.is_empty() {
        return None;
    }
    let subset_sfnt = subsetter::subset(cut.ttf, 0, &remapper).ok()?;
    let mut tables = parse_sfnt_tables(&subset_sfnt)?;
    let orig_tables = parse_sfnt_tables(cut.ttf)?;
    if let Some(os2) = orig_tables.get(b"OS/2") {
        tables.insert(*b"OS/2", os2.clone());
    }
    tables.insert(*b"cmap", build_cmap(&mapped));
    tables.insert(*b"name", build_name_table(cut.subfamily, cut.ps_name));
    tables.insert(
        *b"post",
        build_post_v3(orig_tables.get(b"post").map(Vec::as_slice)),
    );

    pack_woff(&mut tables)
}

fn parse_sfnt_tables(sfnt: &[u8]) -> Option<BTreeMap<[u8; 4], Vec<u8>>> {
    if sfnt.len() < 12 {
        return None;
    }
    let num_tables = u16::from_be_bytes([sfnt[4], sfnt[5]]) as usize;
    if sfnt.len() < 12 + num_tables * 16 {
        return None;
    }
    let mut out = BTreeMap::new();
    for i in 0..num_tables {
        let rec = &sfnt[12 + i * 16..12 + (i + 1) * 16];
        let tag = [rec[0], rec[1], rec[2], rec[3]];
        let offset = u32::from_be_bytes([rec[8], rec[9], rec[10], rec[11]]) as usize;
        let length = u32::from_be_bytes([rec[12], rec[13], rec[14], rec[15]]) as usize;
        let slice = sfnt.get(offset..offset.checked_add(length)?)?;
        out.insert(tag, slice.to_vec());
    }
    Some(out)
}

fn build_cmap(mapped: &[(u32, u16)]) -> Vec<u8> {
    let bmp: Vec<(u16, u16)> = mapped
        .iter()
        .filter_map(|&(cp, gid)| u16::try_from(cp).ok().map(|c| (c, gid)))
        .collect();
    let has_non_bmp = mapped.iter().any(|&(cp, _)| cp > 0xFFFF);
    let fmt4 = build_cmap_format4(&bmp);
    if !has_non_bmp {
        let mut out = Vec::with_capacity(12 + fmt4.len());
        out.extend_from_slice(&0u16.to_be_bytes());
        out.extend_from_slice(&1u16.to_be_bytes());
        out.extend_from_slice(&3u16.to_be_bytes());
        out.extend_from_slice(&1u16.to_be_bytes());
        out.extend_from_slice(&12u32.to_be_bytes());
        out.extend_from_slice(&fmt4);
        out
    } else {
        let fmt12 = build_cmap_format12(mapped);
        let off4 = 20u32;
        let off12 = off4 + fmt4.len() as u32;
        let mut out = Vec::with_capacity(20 + fmt4.len() + fmt12.len());
        out.extend_from_slice(&0u16.to_be_bytes());
        out.extend_from_slice(&2u16.to_be_bytes());
        out.extend_from_slice(&3u16.to_be_bytes());
        out.extend_from_slice(&1u16.to_be_bytes());
        out.extend_from_slice(&off4.to_be_bytes());
        out.extend_from_slice(&3u16.to_be_bytes());
        out.extend_from_slice(&10u16.to_be_bytes());
        out.extend_from_slice(&off12.to_be_bytes());
        out.extend_from_slice(&fmt4);
        out.extend_from_slice(&fmt12);
        out
    }
}

fn build_cmap_format4(bmp: &[(u16, u16)]) -> Vec<u8> {
    let mut segs: Vec<(u16, u16, i16)> = Vec::new();
    for &(cp, gid) in bmp {
        if cp == 0xFFFF {
            continue;
        }
        let delta = (i32::from(gid) - i32::from(cp)) as i16;
        if let Some(last) = segs.last_mut()
            && cp == last.1.saturating_add(1)
            && delta == last.2
        {
            last.1 = cp;
        } else {
            segs.push((cp, cp, delta));
        }
    }
    segs.push((0xFFFF, 0xFFFF, 1));
    let seg_count = segs.len();
    let seg_count_x2 = (seg_count * 2) as u16;
    let entry_selector = seg_count.ilog2() as u16;
    let search_range = (1u16 << entry_selector) * 2;
    let range_shift = seg_count_x2 - search_range;
    let length = (16 + seg_count * 8) as u16;

    let mut out = Vec::with_capacity(usize::from(length));
    out.extend_from_slice(&4u16.to_be_bytes());
    out.extend_from_slice(&length.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&seg_count_x2.to_be_bytes());
    out.extend_from_slice(&search_range.to_be_bytes());
    out.extend_from_slice(&entry_selector.to_be_bytes());
    out.extend_from_slice(&range_shift.to_be_bytes());
    for &(_, end_code, _) in &segs {
        out.extend_from_slice(&end_code.to_be_bytes());
    }
    out.extend_from_slice(&0u16.to_be_bytes());
    for &(start_code, _, _) in &segs {
        out.extend_from_slice(&start_code.to_be_bytes());
    }
    for &(_, _, delta) in &segs {
        out.extend_from_slice(&(delta as u16).to_be_bytes());
    }
    for _ in 0..seg_count {
        out.extend_from_slice(&0u16.to_be_bytes());
    }
    out
}

fn build_cmap_format12(mapped: &[(u32, u16)]) -> Vec<u8> {
    let mut groups: Vec<(u32, u32, u32)> = Vec::new();
    for &(cp, gid) in mapped {
        let gid32 = u32::from(gid);
        if let Some(last) = groups.last_mut()
            && cp == last.1 + 1
            && gid32 == last.2 + (cp - last.0)
        {
            last.1 = cp;
        } else {
            groups.push((cp, cp, gid32));
        }
    }
    let length = (16 + groups.len() * 12) as u32;
    let mut out = Vec::with_capacity(length as usize);
    out.extend_from_slice(&12u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&length.to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&(groups.len() as u32).to_be_bytes());
    for (start_cp, end_cp, start_gid) in groups {
        out.extend_from_slice(&start_cp.to_be_bytes());
        out.extend_from_slice(&end_cp.to_be_bytes());
        out.extend_from_slice(&start_gid.to_be_bytes());
    }
    out
}

fn build_name_table(subfamily: &str, ps_name: &str) -> Vec<u8> {
    let full = if subfamily == "Regular" {
        FACE.to_owned()
    } else {
        format!("{FACE} {subfamily}")
    };
    let entries: [(u16, &str); 5] = [
        (1, FACE),
        (2, subfamily),
        (4, &full),
        (5, "Version 4.0"),
        (6, ps_name),
    ];
    let count = entries.len() as u16;
    let storage_offset = 6 + count * 12;
    let mut storage = Vec::new();
    let mut records = Vec::with_capacity(usize::from(count) * 12);
    for (name_id, value) in entries {
        let off = storage.len() as u16;
        for unit in value.encode_utf16() {
            storage.extend_from_slice(&unit.to_be_bytes());
        }
        let len = (storage.len() as u16) - off;
        records.extend_from_slice(&3u16.to_be_bytes());
        records.extend_from_slice(&1u16.to_be_bytes());
        records.extend_from_slice(&0x0409u16.to_be_bytes());
        records.extend_from_slice(&name_id.to_be_bytes());
        records.extend_from_slice(&len.to_be_bytes());
        records.extend_from_slice(&off.to_be_bytes());
    }
    let mut out = Vec::with_capacity(usize::from(storage_offset) + storage.len());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&count.to_be_bytes());
    out.extend_from_slice(&storage_offset.to_be_bytes());
    out.extend_from_slice(&records);
    out.extend_from_slice(&storage);
    out
}

fn build_post_v3(orig: Option<&[u8]>) -> Vec<u8> {
    let mut out = vec![0u8; 32];
    out[0..4].copy_from_slice(&0x0003_0000u32.to_be_bytes());
    if let Some(src) = orig
        && src.len() >= 16
    {
        out[4..16].copy_from_slice(&src[4..16]);
    }
    out
}

fn sfnt_checksum(data: &[u8]) -> u32 {
    let mut sum = 0u32;
    for chunk in data.chunks(4) {
        let mut word = [0u8; 4];
        word[..chunk.len()].copy_from_slice(chunk);
        sum = sum.wrapping_add(u32::from_be_bytes(word));
    }
    sum
}

/// Packs `tables` into a W3C WOFF 1.0 binary (`wOFF`), computing exact SFNT
/// directory and `head.checkSumAdjustment` checksums.
fn pack_woff(tables: &mut BTreeMap<[u8; 4], Vec<u8>>) -> Option<Vec<u8>> {
    if let Some(head) = tables.get_mut(b"head") {
        if head.len() < 12 {
            return None;
        }
        head[8..12].copy_from_slice(&0u32.to_be_bytes());
    }
    let num_tables = u16::try_from(tables.len()).ok()?;
    let entry_selector = (usize::from(num_tables)).ilog2() as u16;
    let search_range = (1u16 << entry_selector) * 16;
    let range_shift = num_tables * 16 - search_range;

    let mut sfnt_header = [0u8; 12];
    sfnt_header[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    sfnt_header[4..6].copy_from_slice(&num_tables.to_be_bytes());
    sfnt_header[6..8].copy_from_slice(&search_range.to_be_bytes());
    sfnt_header[8..10].copy_from_slice(&entry_selector.to_be_bytes());
    sfnt_header[10..12].copy_from_slice(&range_shift.to_be_bytes());

    // Compute SFNT directory checksums and `head.checkSumAdjustment`.
    let mut total_sfnt_size = 12usize + usize::from(num_tables) * 16;
    let mut dir_bytes = Vec::with_capacity(usize::from(num_tables) * 16);
    let mut table_sum_total = 0u32;
    let mut cur_sfnt_off = total_sfnt_size as u32;
    for (tag, data) in tables.iter() {
        let csum = sfnt_checksum(data);
        let len = data.len() as u32;
        dir_bytes.extend_from_slice(tag);
        dir_bytes.extend_from_slice(&csum.to_be_bytes());
        dir_bytes.extend_from_slice(&cur_sfnt_off.to_be_bytes());
        dir_bytes.extend_from_slice(&len.to_be_bytes());
        let padded = (data.len() + 3) & !3;
        total_sfnt_size += padded;
        cur_sfnt_off += padded as u32;
        table_sum_total = table_sum_total.wrapping_add(csum);
    }
    let font_csum = sfnt_checksum(&sfnt_header)
        .wrapping_add(sfnt_checksum(&dir_bytes))
        .wrapping_add(table_sum_total);
    let adjustment = 0xB1B0_AFBAu32.wrapping_sub(font_csum);
    if let Some(head) = tables.get_mut(b"head") {
        head[8..12].copy_from_slice(&adjustment.to_be_bytes());
    }

    // Compress each table with zlib (storing uncompressed if not smaller).
    let dir_start = 44usize;
    let data_start = dir_start + usize::from(num_tables) * 20;
    let mut payload = Vec::new();
    let mut woff_dir = Vec::with_capacity(usize::from(num_tables) * 20);
    for (tag, orig) in tables.iter() {
        let csum = if tag == b"head" {
            let mut zeroed = orig.clone();
            zeroed[8..12].copy_from_slice(&0u32.to_be_bytes());
            sfnt_checksum(&zeroed)
        } else {
            sfnt_checksum(orig)
        };
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
        let compressed = encoder.write_all(orig).and_then(|()| encoder.finish()).ok();
        let stored: &[u8] = match &compressed {
            Some(c) if c.len() < orig.len() => c.as_slice(),
            _ => orig.as_slice(),
        };
        let offset = (data_start + payload.len()) as u32;
        let comp_len = stored.len() as u32;
        let orig_len = orig.len() as u32;
        payload.extend_from_slice(stored);
        while payload.len() % 4 != 0 {
            payload.push(0);
        }
        woff_dir.extend_from_slice(tag);
        woff_dir.extend_from_slice(&offset.to_be_bytes());
        woff_dir.extend_from_slice(&comp_len.to_be_bytes());
        woff_dir.extend_from_slice(&orig_len.to_be_bytes());
        woff_dir.extend_from_slice(&csum.to_be_bytes());
    }

    let total_woff_len = (data_start + payload.len()) as u32;
    let mut out = Vec::with_capacity(total_woff_len as usize);
    out.extend_from_slice(b"wOFF");
    out.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    out.extend_from_slice(&total_woff_len.to_be_bytes());
    out.extend_from_slice(&num_tables.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&(total_sfnt_size as u32).to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&woff_dir);
    out.extend_from_slice(&payload);
    Some(out)
}

/// The cuts of Inter the words of `svg` are set in, as (bold, italic):
/// those of the runs inside a text that names Inter first, without the
/// runs that name a face of their own (`""code""`). A text without runs
/// is set in the regular cut.
fn cuts(svg: &str) -> Vec<(bool, bool)> {
    let ours = format!("font-family=\"{FACE}");
    let mut found = Vec::new();
    let mut rest = svg;
    while let Some(at) = rest.find("<text") {
        rest = &rest[at..];
        let end = rest.find("</text>").unwrap_or(rest.len());
        let (text, after) = rest.split_at(end);
        rest = after;
        let open = &text[..text.find('>').unwrap_or(text.len())];
        if !open.contains(&ours) {
            continue;
        }
        let cut = |tag: &str| {
            (
                tag.contains("font-weight=\"bold\""),
                tag.contains("font-style=\"italic\""),
            )
        };
        let mut runs = 0;
        for run in text.split("<tspan").skip(1) {
            let tag = &run[..run.find('>').unwrap_or(run.len())];
            runs += 1;
            if !tag.contains("font-family=") && !found.contains(&cut(tag)) {
                found.push(cut(tag));
            }
        }
        if runs == 0 && !found.contains(&cut(open)) {
            found.push(cut(open));
        }
    }
    found
}

static HAND: LazyLock<String> = LazyLock::new(|| {
    format!(
        "@font-face{{font-family:{HAND_FONT};src:url(\"data:font/woff2;base64,{}\") format(\"woff2\");}}",
        base64(WOFF2)
    )
});

static INTER: LazyLock<Vec<String>> = LazyLock::new(|| {
    CUTS.iter()
        .map(|cut| {
            format!(
                "@font-face{{font-family:{FACE};font-weight:{};font-style:{};src:url(\"data:font/woff2;base64,{}\") format(\"woff2\");}}",
                if cut.bold { 700 } else { 400 },
                if cut.italic { "italic" } else { "normal" },
                base64(cut.woff2)
            )
        })
        .collect()
});

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        let n = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use std::io::Read as _;

    use flate2::read::ZlibDecoder;

    use super::*;

    fn picture(texts: &str) -> String {
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="40">{texts}</svg>"#)
    }

    fn unpack_woff_to_sfnt(woff: &[u8]) -> Vec<u8> {
        assert_eq!(&woff[0..4], b"wOFF");
        let num_tables = u16::from_be_bytes([woff[12], woff[13]]) as usize;
        let entry_selector = num_tables.ilog2() as u16;
        let search_range = (1u16 << entry_selector) * 16;
        let range_shift = (num_tables as u16) * 16 - search_range;
        let mut sfnt = Vec::new();
        sfnt.extend_from_slice(&woff[4..8]);
        sfnt.extend_from_slice(&(num_tables as u16).to_be_bytes());
        sfnt.extend_from_slice(&search_range.to_be_bytes());
        sfnt.extend_from_slice(&entry_selector.to_be_bytes());
        sfnt.extend_from_slice(&range_shift.to_be_bytes());
        let mut payloads = Vec::new();
        let mut sfnt_dir = Vec::new();
        let mut cur_off = (12 + num_tables * 16) as u32;
        for i in 0..num_tables {
            let e = &woff[44 + i * 20..44 + (i + 1) * 20];
            let tag = &e[0..4];
            let off = u32::from_be_bytes([e[4], e[5], e[6], e[7]]) as usize;
            let comp_len = u32::from_be_bytes([e[8], e[9], e[10], e[11]]) as usize;
            let orig_len = u32::from_be_bytes([e[12], e[13], e[14], e[15]]) as usize;
            let csum = &e[16..20];
            let raw = &woff[off..off + comp_len];
            let decoded = if comp_len < orig_len {
                let mut dec = ZlibDecoder::new(raw);
                let mut buf = Vec::new();
                dec.read_to_end(&mut buf).unwrap();
                buf
            } else {
                raw.to_vec()
            };
            assert_eq!(decoded.len(), orig_len);
            sfnt_dir.extend_from_slice(tag);
            sfnt_dir.extend_from_slice(csum);
            sfnt_dir.extend_from_slice(&cur_off.to_be_bytes());
            sfnt_dir.extend_from_slice(&(orig_len as u32).to_be_bytes());
            payloads.extend_from_slice(&decoded);
            while payloads.len() % 4 != 0 {
                payloads.push(0);
            }
            cur_off = (12 + num_tables * 16 + payloads.len()) as u32;
        }
        sfnt.extend_from_slice(&sfnt_dir);
        sfnt.extend_from_slice(&payloads);
        sfnt
    }

    /// An exported SVG subsets each used cut of Inter to the diagram's own
    /// characters (a few KB per cut, well under 6 KB, sanitized intact).
    #[test]
    fn an_svg_carries_the_cuts_its_words_are_set_in() {
        let faces = omaspec_uml::INTER_FACES;
        let plain = picture(&format!(
            r#"<text font-family="{faces}"><tspan x="1" y="9" font-size="12">Idle</tspan></text>"#
        ));
        let carried = embed(&plain);
        assert_eq!(carried.matches("@font-face").count(), 1, "{carried}");
        assert!(carried.contains("font-family:Inter;font-weight:400;font-style:normal;"));
        assert!(carried.starts_with(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="40"><style>@font-face"#
        ));
        assert!(
            carried.len() < plain.len() + 5_000,
            "subsetted cut is compact (got {} bytes)",
            carried.len() - plain.len()
        );
        // Passes sanitizer intact (`data:font/woff;base64,...`).
        let clean = crate::sanitize::sanitize(&carried).unwrap();
        assert!(clean.contains("data:font/woff;base64,"), "{clean}");

        // Verify the WOFF unpacks to a valid SFNT containing only 'I','d','l','e'.
        use skrifa::MetadataProvider as _;
        let chars: BTreeSet<char> = "Idle".chars().collect();
        let woff = subset_woff(&CUTS[0], &chars).unwrap();
        let sfnt = unpack_woff_to_sfnt(&woff);
        let parsed = skrifa::FontRef::new(&sfnt).unwrap();
        let orig = skrifa::FontRef::new(CUTS[0].ttf).unwrap();
        let parsed_metrics = parsed.glyph_metrics(
            skrifa::instance::Size::unscaled(),
            skrifa::instance::LocationRef::default(),
        );
        let orig_metrics = orig.glyph_metrics(
            skrifa::instance::Size::unscaled(),
            skrifa::instance::LocationRef::default(),
        );
        for ch in ['I', 'd', 'l', 'e'] {
            let sub_gid = parsed.charmap().map(ch).expect("subset has used char");
            let orig_gid = orig.charmap().map(ch).unwrap();
            assert_eq!(
                parsed_metrics.advance_width(sub_gid),
                orig_metrics.advance_width(orig_gid),
                "advance width preserved for {ch}"
            );
        }
        assert!(parsed.charmap().map('Z').is_none(), "unused char excluded");

        let mixed = picture(&format!(
            r#"<text font-family="{faces}"><tspan font-weight="bold">Idle</tspan><tspan font-style="italic">on</tspan><tspan font-weight="bold" font-family="Courier New">x</tspan></text>"#
        ));
        assert_eq!(cuts(&mixed), [(true, false), (false, true)]);
        assert_eq!(embed(&mixed).matches("@font-face").count(), 2);

        // Another face's words, and a picture without words, carry none.
        let other = picture(r#"<text font-family="Lato"><tspan>Idle</tspan></text>"#);
        assert_eq!(embed(&other), other);
        assert_eq!(embed(&picture("")), picture(""));
        // A text without runs is set in the regular cut.
        let bare = picture(r#"<text font-family="Inter, sans-serif">Idle</text>"#);
        assert_eq!(cuts(&bare), [(false, false)]);

        // A picture that stands in a page with others carries their cuts
        // and characters too, each cut once.
        let bold = picture(&format!(
            r#"<text font-family="{faces}"><tspan font-weight="bold">Idle</tspan></text>"#
        ));
        let carried = embed_with(&bold, &[&plain, &mixed]);
        assert_eq!(carried.matches("@font-face").count(), 3, "{carried}");
        assert!(carried.contains("font-weight:400;font-style:normal;"));
        assert_eq!(embed_with(&bold, &[]), embed(&bold));
    }

    /// The cuts are the ones drawn with, whatever is installed, and each
    /// has the characters the engine measures.
    #[test]
    fn the_four_cuts_are_loaded_first() {
        let mut fonts = usvg::fontdb::Database::new();
        load(&mut fonts);
        let inter: Vec<_> = fonts
            .faces()
            .filter(|f| f.families.iter().any(|(name, _)| name == FACE))
            .collect();
        assert_eq!(inter.len(), 4);
        let sample = "Idle → Busy (α, β, Ж, —, «ok»)";
        for cut in &CUTS {
            let font = skrifa::FontRef::new(cut.ttf).unwrap();
            let map = skrifa::MetadataProvider::charmap(&font);
            for ch in sample.chars() {
                assert!(map.map(ch).is_some(), "missing {ch:?}");
            }
        }
    }
}
