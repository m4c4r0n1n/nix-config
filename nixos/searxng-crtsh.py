from urllib.parse import urlencode

about = {
    "website": "https://crt.sh",
    "wikidata_id": None,
    "official_api_documentation": None,
    "use_official_api": False,
    "require_api_key": False,
    "results": "JSON",
}

categories = ["security"]
paging = False

base_url = "https://crt.sh/"


def _domain(query):
    return query.strip().lower().removeprefix("https://").removeprefix("http://").split("/")[0]


def request(query, params):
    params["url"] = f"{base_url}?{urlencode({'q': '%.' + _domain(query), 'output': 'json'})}"
    return params


def response(resp):
    seen = {}
    for row in resp.json():
        for name in str(row.get("name_value", "")).splitlines():
            name = name.strip().lower()
            if name and name not in seen:
                seen[name] = row
    results = []
    for name, row in sorted(seen.items()):
        issuer = str(row.get("issuer_name", "")).split("O=")[-1].split(",")[0]
        first = str(row.get("not_before", ""))[:10]
        results.append(
            {
                "url": f"{base_url}?{urlencode({'q': name})}",
                "title": name,
                "content": f"certificate from {issuer}, valid from {first}",
            }
        )
    return results
