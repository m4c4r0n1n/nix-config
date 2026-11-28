from urllib.parse import urlencode

about = {
    "website": "https://web.archive.org",
    "wikidata_id": None,
    "official_api_documentation": "https://github.com/internetarchive/wayback/tree/master/wayback-cdx-server",
    "use_official_api": True,
    "require_api_key": False,
    "results": "JSON",
}

categories = ["security"]
paging = False

cdx_url = "https://web.archive.org/cdx/search/cdx"


def request(query, params):
    target = query.strip().removeprefix("https://").removeprefix("http://").rstrip("/")
    args = {
        "url": target + "/*",
        "output": "json",
        "fl": "original,timestamp,statuscode,mimetype",
        "collapse": "urlkey",
        "limit": "200",
    }
    params["url"] = f"{cdx_url}?{urlencode(args)}"
    return params


def response(resp):
    rows = resp.json()
    results = []
    for original, stamp, status, mime in rows[1:]:
        results.append(
            {
                "url": f"https://web.archive.org/web/{stamp}/{original}",
                "title": original,
                "content": f"{status} {mime}, archived {stamp[:4]}-{stamp[4:6]}-{stamp[6:8]}",
            }
        )
    return results
