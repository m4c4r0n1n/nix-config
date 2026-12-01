import base64
import binascii
import json
import re
import typing
from pathlib import Path

from searx.plugins import Plugin, PluginInfo
from searx.result_types import EngineResults

if typing.TYPE_CHECKING:
    from searx.search import SearchWithPlugins
    from searx.extended_types import SXNG_Request
    from searx.plugins import PluginCfg

DATA = Path(__file__).parent.parent / "data" / "hashcat.json"
MODES_URL = "https://hashcat.net/wiki/doku.php?id=example_hashes"
MAX_QUERY = 4096
SHOWN = 8

# Checked first so the usual CTF answers lead the list.
COMMON = [0, 1000, 100, 1400, 1700, 3200, 1800, 500, 7400, 1600, 400, 13100, 18200, 5600,
          5500, 2100, 10, 20, 110, 120, 1410, 1420, 1710, 1720, 1100, 300, 200, 3000, 900, 2600,
          1300, 10800, 17400, 17600, 6000, 16500, 22000, 7900, 10000, 124, 34000]
RANK = {mode: i for i, mode in enumerate(COMMON)}

HEX = re.compile(r"[0-9a-fA-F]+")
HEX_SALT = re.compile(r"([0-9a-fA-F]+):[^:]+")
PREFIX = re.compile(r"\$[A-Za-z0-9_+-]{1,20}\$|\{[A-Za-z0-9-]{1,12}\}|0x0[0-9]00|[A-Za-z][A-Za-z0-9_-]{0,19}[$:*]")
PREFIX_TAG = re.compile(r"\*?\d{1,4}[$*]")
BCRYPT = re.compile(r"\$2[abxy]\$")
NETNTLMV2 = re.compile(r"[^:]+::[^:]*:[0-9a-fA-F]{16}:[0-9a-fA-F]{32}:[0-9a-fA-F]+")
NETNTLMV1 = re.compile(r"[^:]*::[^:]*:[0-9a-fA-F]{48}:[0-9a-fA-F]{48}:[0-9a-fA-F]{16}")
JWT = re.compile(r"eyJ[A-Za-z0-9_-]+\.eyJ[A-Za-z0-9_-]*\.[A-Za-z0-9_-]*")
B64 = re.compile(r"[A-Za-z0-9+/_-]+={0,2}")
HEX_BYTES = re.compile(r"(?:0x)?[0-9a-fA-F]{2}(?:[\s:]?[0-9a-fA-F]{2}){3,}")
BINARY = re.compile(r"[01]{8}(?:\s?[01]{8}){1,}")


def prefix_keys(text):
    m = PREFIX.match(text)
    if not m:
        return None, None
    base = m.group(0)
    if BCRYPT.match(base):
        return "$2a$", None
    tag = PREFIX_TAG.match(text, m.end()) if base.endswith("$") else None
    return base, base + tag.group(0) if tag else None


def build_index(modes):
    index = {"hex": {}, "hexsalt": {}, "prefix": {}, "tagged": {}, "names": {}}
    for key, info in modes.items():
        mode = int(key)
        example = info.get("example_hash") or ""
        length = info.get("length", len(example))
        index["names"][mode] = info.get("name", key)
        if length == len(example) and HEX.fullmatch(example):
            index["hex"].setdefault(len(example), []).append(mode)
            continue
        m = HEX_SALT.fullmatch(example) if length == len(example) else None
        if m:
            index["hexsalt"].setdefault(len(m.group(1)), []).append(mode)
            continue
        base, tagged = prefix_keys(example)
        if base:
            index["prefix"].setdefault(base, []).append((mode, length))
        if tagged:
            index["tagged"].setdefault(tagged, []).append((mode, length))
    return index


def load_index(path=DATA):
    with open(path, encoding="utf-8") as f:
        return build_index(json.load(f))


def ranked(modes, length=None, lengths=None):
    def key(mode):
        same_length = lengths is not None and lengths.get(mode) == length
        return (not same_length, RANK.get(mode, len(RANK)), mode)

    return sorted(set(modes), key=key)


def identify(text, index):
    if NETNTLMV2.fullmatch(text):
        return [5600]
    if NETNTLMV1.fullmatch(text):
        return [5500]
    if JWT.fullmatch(text):
        return [16500]
    if text.startswith("*") and len(text) == 41 and HEX.fullmatch(text[1:]):
        return [300]
    if HEX.fullmatch(text):
        if len(text) < 16 or text.isdigit():
            return []
        return ranked(index["hex"].get(len(text), []))
    m = HEX_SALT.fullmatch(text)
    if m and HEX.fullmatch(m.group(1)):
        found = index["hexsalt"].get(len(m.group(1)), [])
        if found:
            return ranked(found)
    base, tagged = prefix_keys(text)
    found = index["tagged"].get(tagged) if tagged else None
    if not found and base:
        found = index["prefix"].get(base)
    if found:
        lengths = dict(found)
        return ranked(lengths, len(text), lengths)
    return []


def printable(raw):
    try:
        text = raw.decode("utf-8")
    except UnicodeDecodeError:
        return None
    if len(text.strip()) < 4 or not all(c.isprintable() or c in "\r\n\t" for c in text):
        return None
    return text


def b64(text):
    text = text.replace("-", "+").replace("_", "/")
    try:
        return base64.b64decode(text + "=" * (-len(text) % 4), validate=True)
    except (binascii.Error, ValueError):
        return None


def decode(text):
    found = []
    if JWT.fullmatch(text):
        header, payload = text.split(".")[:2]
        parts = [printable(b64(header) or b""), printable(b64(payload) or b"")]
        if parts[0]:
            found.append(("JWT header", parts[0]))
        if parts[1]:
            found.append(("JWT payload", parts[1]))
        return found
    if HEX_BYTES.fullmatch(text):
        digits = re.sub(r"[\s:]", "", text.removeprefix("0x"))
        decoded = printable(bytes.fromhex(digits)) if len(digits) % 2 == 0 else None
        if decoded:
            found.append(("Hex decoded", decoded))
    if BINARY.fullmatch(text):
        bits = re.sub(r"\s", "", text)
        if len(bits) % 8 == 0:
            decoded = printable(int(bits, 2).to_bytes(len(bits) // 8, "big"))
            if decoded:
                found.append(("Binary decoded", decoded))
    if len(text) >= 8 and B64.fullmatch(text) and not HEX.fullmatch(text):
        raw = b64(text)
        decoded = printable(raw) if raw else None
        if decoded:
            found.append(("Base64 decoded", decoded))
    return found


class SXNGPlugin(Plugin):
    id = "hashid"

    def __init__(self, plg_cfg: "PluginCfg") -> None:
        super().__init__(plg_cfg)
        self.index = load_index()
        self.info = PluginInfo(
            id=self.id,
            name="Hash identifier",
            description="Names the hash type of a pasted hash with its hashcat mode, and decodes Base64, hex, binary and JWT.",
            examples=["5f4dcc3b5aa765d61d8327deb882cf99"],
            preference_section="query",
        )

    def post_search(self, request: "SXNG_Request", search: "SearchWithPlugins") -> EngineResults:
        results = EngineResults()
        text = search.search_query.query.strip()
        if search.search_query.pageno > 1 or len(text) > MAX_QUERY:
            return results
        if " " in text and not (HEX_BYTES.fullmatch(text) or BINARY.fullmatch(text)):
            return results

        modes = identify(text, self.index)
        if modes:
            names = [f"{self.index['names'].get(m, m)} (-m {m})" for m in modes[:SHOWN]]
            more = f", {len(modes) - SHOWN} more" if len(modes) > SHOWN else ""
            results.add(results.types.Answer(answer="Hash type: " + ", ".join(names) + more, url=MODES_URL))

        for label, value in decode(text):
            results.add(results.types.Answer(answer=f"{label}: {value[:1000]}"))
        return results
