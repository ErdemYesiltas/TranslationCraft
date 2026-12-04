"""Writes the ICU cases the oracle runs: python3 icu_cases.py, then node run.mjs."""
import json, os
out = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "crates", "core", "tests", "oracle")
D = 1767355200000 + 13*3600*1000 + 5*60*1000 + 9000  # 2026-01-02 13:05:09 UTC
COUNTS = [0, 1, 2, 3, 5, 11, 21, 101, 1.5, -1, 1000000]
NAMES = [{"name": "Ada"}, {"name": 0}, {"name": ""}, {"name": None}, {"name": 3.5}, {"name": -0.0}, {"name": 1e21}, {"name": True}, {}]
msgs = []  # (message, [values...], [lngs])
def m(msg, values, lngs=("en",)): msgs.append((msg, values, list(lngs)))
LNG = ("en", "de", "ru", "ar", "ja", "tr", "fr")
m("Hello", [{}])
m("Hello {name}", NAMES)
m("{ name }!", [{"name": "Ada"}])
m("{a} and {b}", [{"a": "A", "b": "B"}, {"a": "A"}])
m("It''s {name}", [{"name": "Ada"}])
m("'{name}' is literal", [{}])
m("Price '{'x'}' end", [{}])
m("l'article {x}", [{"x": "X"}])
m("unclosed {x", [{"x": "X"}])
m("quote '{unclosed", [{}])
m("''{x}''", [{"x": "X"}])
m("it'''s {x}", [{"x": "X"}])
m("a {b} '' c", [{"b": "B"}])
m("'#' outside {x} #", [{"x": "X"}])
m("{count, plural, one {# item} other {# items}}", [{"count": c} for c in COUNTS] + [{"count": "5"}, {}], LNG)
m("{count, plural, =0 {none} one {one} other {# many}}", [{"count": c} for c in COUNTS], ("en", "ru"))
m("{count, plural, offset:1 =0 {nobody} =1 {just {name}} one {{name} and # other} other {{name} and # others}}", [{"count": c, "name": "Ada"} for c in COUNTS], ("en", "ru"))
m("{count, selectordinal, one {#st} two {#nd} few {#rd} other {#th}}", [{"count": c} for c in [1, 2, 3, 4, 11, 12, 13, 21, 22, 23, 101]], ("en", "tr"))
m("{count, plural, zero {z} one {o} two {t} few {f} many {m} other {x #}}", [{"count": c} for c in COUNTS], ("ar", "ru", "fr", "ja"))
m("{gender, select, male {He} female {She} other {They}}", [{"gender": g} for g in ["male", "female", "x", 1]] + [{}])
m("{gender, select, male {He has {count, plural, one {# cat} other {# cats}}} other {They have {count, plural, one {# cat} other {# cats}}}}", [{"gender": "male", "count": 1}, {"gender": "female", "count": 3}], ("en", "de"))
m("{count, plural, one {{gender, select, male {# he} other {# they}}} other {#}}", [{"count": 1, "gender": "male"}, {"count": 2, "gender": "male"}])
m("{count, plural, one {'#' literal} other {# '#'}}", [{"count": 1}, {"count": 4}])
m("{n, plural, other {# '{'n'}'}}", [{"n": 7}])
m("{n, plural, =1.5 {x} other {y}}", [{"n": 1}])
m("{n, select, 1 {one} other {o}}", [{"n": 1}, {"n": "1"}, {"n": 2}])
m("{flag, select, true {yes} other {no}}", [{"flag": True}, {"flag": False}])
m("{g, select, x {{a}} other {plain}}", [{"g": "y"}, {"g": "x"}, {"g": "x", "a": "A"}])
m("{count, plural, one {x}}", [{"count": 1}])
m("{g, select, a {x} a {y} other {z}}", [{"g": "a"}])
m("{{x}}", [{"x": "X"}])
m("{user.name}", [{"user": {"name": "Ada"}}])
m("{name, }", [{"name": "Ada"}])
m("{name, bogus}", [{"name": "Ada"}])
m("<b>{name}</b> and <0>click</0> <br/>", [{"name": "Ada"}])
m("See $t(other) and {x}", [{"x": "X"}])
NUMS = [{"n": v} for v in [1234.5, 0, -3.25, 0.5, 1e6, 12345678.9, "12.5", 1.005]]
for st in ["", ", integer", ", percent", ", currency", ", foo", ", ::currency/EUR", ", ::currency/JPY unit-width-full-name", ", ::currency/USD unit-width-narrow",
           ", ::percent .00", ", ::%x100", ", ::compact-short", ", ::compact-long", ", ::.##", ", ::.00", ", ::.0#", ", ::@@", ", ::@@#", ", ::sign-always", ", ::sign-except-zero",
           ", ::group-off", ", ::precision-integer", ", ::000", ", ::scientific", ", ::unit/kilometer", ", ::rounding-mode-floor .0", ", ::currency/EUR sign-accounting", ", ::.00/w", ", ::"]:
    m("{n, number" + st + "}", NUMS, ("en", "de", "fr", "ar", "ja"))
DATES = [{"d": D}, {"d": 0}, {"d": "2026-01-02"}, {"d": "x"}]
for st in ["date", "date, short", "date, medium", "date, long", "date, full", "time", "time, short", "time, medium", "time, long", "time, full",
           "date, ::yyyyMMMd", "date, ::EEEEdMMMM", "date, ::yMd", "date, ::yyMMdd", "time, ::hhmma", "time, ::Hm", "time, ::jmm", "time, ::Hms", "date, ::GGGGy",
           "date, ::yQQQ", "date, ::Yw", "date, bogus"]:
    m("{d, " + st + "}", DATES, ("en", "de", "ru", "ja", "tr"))
lngs = sorted({l for _, _, ls in msgs for l in ls})
files = []
for l in lngs:
    table = {f"k{i}": msg for i, (msg, _, ls) in enumerate(msgs) if l in ls}
    files.append({"lng": l, "ns": "icu", "table": table})
calls = []
for i, (msg, values, ls) in enumerate(msgs):
    for l in ls:
        for v in values:
            calls.append({"lng": l, "ns": "icu", "key": f"k{i}", "values": v})
lookup = {
    "name": "icu lookup",
    "source": "en",
    "options": {"icu": True},
    "files": [
        {"lng": "en", "ns": "common", "table": {"item": "{count, plural, one {# thing} other {# things}}", "item_one": "suffix one", "item_other": "suffix other",
                                              "friend": "{context, select, male {boyfriend} other {friend}}", "friend_male": "suffix male", "only": "{count, plural, one {# x} other {# xs}}",
                                              "nest": "$t(item) {count}", "deep": {"er": "Deep {x}"}}},
        {"lng": "ru", "ns": "common", "table": {"item": "{count, plural, one {# вещь} few {# вещи} many {# вещей} other {# вещи}}"}},
    ],
    "calls": [{"lng": l, "ns": "common", "key": k, "values": v} for l in ["en", "ru"] for k, v in [
        ("item", {"count": 1}), ("item", {"count": 3}), ("item", {"count": 5}), ("friend", {"context": "male"}), ("friend", {}), ("only", {"count": 3}), ("only", {"count": 1}),
        ("nest", {"count": 2}), ("deep.er", {"x": "X"}), ("missing", {})]],
}
json.dump([{"name": "icu messages", "source": "en", "options": {"icu": True}, "files": files, "calls": calls}, lookup], open(out + "/icu.json", "w"), ensure_ascii=False, indent=1)
json.dump(sorted({msg for msg, _, _ in msgs} | {v for f in lookup["files"] for v in f["table"].values() if isinstance(v, str)}), open(out + "/icu.parse.json", "w"), ensure_ascii=False, indent=1)
print(len(msgs), "messages", len(calls), "calls")
