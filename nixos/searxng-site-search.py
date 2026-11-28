from os.path import dirname
from urllib.parse import urlparse

from searx.enginelib.traits import EngineTraits, EngineTraitsMap
from searx.utils import load_module

about = {
    "website": None,
    "wikidata_id": None,
    "official_api_documentation": None,
    "use_official_api": False,
    "require_api_key": False,
    "results": "HTML",
}

categories = ["security"]
paging = False
time_range_support = False
safesearch = True
base_engine = "brave"
base_settings = {}
sites = []

_base = None


def setup(engine_settings):
    global _base
    _base = load_module(base_engine + ".py", dirname(__file__))
    _base.logger = logger
    _base.name = engine_settings["name"]
    for key, value in base_settings.items():
        setattr(_base, key, value)
    known = EngineTraitsMap.from_data()
    traits = known.get(base_engine) or known.get(base_engine.replace("_", " "))
    traits = traits.copy() if traits else EngineTraits(data_type="traits_v1")
    _base.traits = traits
    _base.language_support = bool(traits.languages or traits.regions)
    setup_base = getattr(_base, "setup", None)
    return setup_base(engine_settings) is not False if setup_base else True


def request(query, params):
    if len(sites) == 1:
        limited = f"{query} site:{sites[0]}"
    else:
        joiner = " | " if base_engine == "yandex" else " OR "
        limited = f"{query} (" + joiner.join(f"site:{s}" for s in sites) + ")"
    _base.request(limited, params)
    return params


def _wanted(url):
    if not url:
        return True
    parsed = urlparse(url)
    host = (parsed.hostname or "").lower()
    for site in sites:
        domain, _, prefix = site.partition("/")
        if host == domain or host.endswith("." + domain):
            if not prefix or parsed.path.lstrip("/").startswith(prefix):
                return True
    return False


def response(resp):
    results = _base.response(resp)
    results[:] = [r for r in results if _wanted(r.get("url") if isinstance(r, dict) else getattr(r, "url", None))]
    return results
