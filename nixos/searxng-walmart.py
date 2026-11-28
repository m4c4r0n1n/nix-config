import json
import re
from urllib.parse import urlencode

about = {
    "website": "https://www.walmart.com",
    "wikidata_id": "Q483551",
    "official_api_documentation": None,
    "use_official_api": False,
    "require_api_key": False,
    "results": "HTML",
}

categories = ["shopping"]
paging = True

base_url = "https://www.walmart.com"
_data = re.compile(r'<script id="__NEXT_DATA__"[^>]*>(.*?)</script>', re.S)


def request(query, params):
    args = {"q": query}
    if params["pageno"] > 1:
        args["page"] = params["pageno"]
    params["url"] = f"{base_url}/search?{urlencode(args)}"
    params["headers"]["Accept-Language"] = "en-US,en;q=0.9"
    params["headers"]["Accept"] = "text/html,application/xhtml+xml"
    return params


def _price(item):
    lines = ((item.get("priceInfo") or {}).get("priceDetails") or {}).get("priceLines") or []
    now = was = ""
    for line in lines:
        for value in line.get("values") or []:
            if value.get("key") == "PRICE" and not now:
                now = value.get("value") or ""
            if value.get("key") == "WAS_PRICE":
                was = value.get("value") or ""
    if not now and item.get("price"):
        now = str(item["price"])
    if not now:
        return ""
    return f"${now}" + (f" (was ${was})" if was else "")


def response(resp):
    found = _data.search(resp.text)
    if not found:
        return []
    data = json.loads(found.group(1))
    stacks = data.get("props", {}).get("pageProps", {}).get("initialData", {}).get("searchResult", {}).get("itemStacks") or []
    results = []
    seen = set()
    for stack in stacks:
        for item in stack.get("items") or []:
            if item.get("__typename") != "Product" or not item.get("canonicalUrl") or not item.get("name"):
                continue
            url = base_url + item["canonicalUrl"].split("?")[0]
            if url in seen:
                continue
            seen.add(url)
            info = []
            if item.get("averageRating"):
                info.append(f"{item['averageRating']}/5 ({item.get('numberOfReviews') or 0} reviews)")
            if item.get("sellerName"):
                info.append(f"sold by {item['sellerName']}")
            results.append(
                {
                    "url": url,
                    "title": item["name"],
                    "content": " · ".join(info),
                    "price": _price(item),
                    "thumbnail": (item.get("imageInfo") or {}).get("thumbnailUrl") or "",
                    "template": "products.html",
                }
            )
    return results
