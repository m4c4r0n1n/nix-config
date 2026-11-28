from urllib.parse import urlencode

from searx.utils import eval_xpath, eval_xpath_list, extract_text

about = {
    "website": "https://www.bing.com/shop",
    "wikidata_id": None,
    "official_api_documentation": None,
    "use_official_api": False,
    "require_api_key": False,
    "results": "HTML",
}

categories = ["shopping"]
paging = False

base_url = "https://www.bing.com"


def request(query, params):
    params["url"] = f"{base_url}/shop?{urlencode({'q': query})}"
    params["headers"]["Accept-Language"] = "en-US,en;q=0.9"
    params["cookies"]["_EDGE_CD"] = "m=en-us&u=en-us"
    return params


def response(resp):
    results = []
    for item in eval_xpath_list(resp.html(), '//li[contains(@class, "br-item")]'):
        link = eval_xpath(item, './/a[contains(@class, "br-titlelink")]')
        if not link:
            continue
        href = link[0].get("href") or ""
        title = extract_text(eval_xpath(link[0], ".//span/@title")) or extract_text(link[0])
        if not href or not title:
            continue
        if href.startswith("/"):
            href = base_url + href
        price = extract_text(eval_xpath(item, './/div[contains(@class, "pd-price")]'))
        seller = extract_text(
            eval_xpath(item, './/div[contains(concat(" ", normalize-space(@class), " "), " br-sellerName ")]')
        )
        thumbnail = extract_text(eval_xpath(item, ".//img/@src")) or ""
        results.append(
            {
                "url": href,
                "title": title,
                "content": seller or "",
                "price": price or "",
                "thumbnail": thumbnail if thumbnail.startswith("http") else "",
                "template": "products.html",
            }
        )
    return results
