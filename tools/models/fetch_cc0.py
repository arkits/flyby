"""Download the public-domain (CC0) source models that `cc0.py` converts.

    SKETCHFAB_TOKEN=... python3 -I tools/models/fetch_cc0.py OUT_DIR
    python3 -I tools/models/fetch_cc0.py OUT_DIR --token-file FILE

Sketchfab only serves downloads to a signed-in account: pass an API token
(sketchfab.com > Settings > Password & API) through the environment or a
file.  Never commit the token.  Each model's licence is checked to still
be CC0 before it is fetched.  The downloads are written as `<SOURCE>.glb`,
and `sources.json` records where each one came from.
"""

import json
import os
import sys
import time
import urllib.request

API = "https://api.sketchfab.com/v3/models/"

# all by mgg8 on Sketchfab (https://sketchfab.com/mgg8), CC0 1.0
SOURCES = {
    "A6": "09c7fcf23a234901947bacd24e8335fc",  # Grumman A-6E Intruder
    "AV8B": "b3c9e80684964b9bb4bd77f98e521a8c",  # AV-8B Harrier II
    "EA6B": "bcd4d74536724f93ab8cc906ff19ebf9",  # Grumman EA-6B Prowler
    "F117A": "d2f70e9a286f483da928178f45e9eb27",  # Lockheed F-117A Nighthawk
    "F14": "03f4326745d048e6961390af1e1953be",  # Grumman F-14 Tomcat
    "F15": "524f9394057e46ec8424d4a356f794b7",  # F-15A Eagle
    "F16": "428df58bfd654a3190f6f620d2f7913f",  # F-16C Fighting Falcon
    "F18": "79f3166d15d44814b1727fb5a285ae1f",  # F/A-18 Hornet
    "F86": "41576107cefd4ab2992be47d4d848428",  # Canadair Sabre F.4
    "MIG21": "e23e79075b9e41c3badd18bf43dc15c7",  # MiG-21PF Fishbed
    "MIG23": "973b9b90c3ff4d88a8e39d2d12a4aee4",  # MiG-23ML Flogger
    "MRG2000": "b4a64749d0eb4b90a492ea2f1e101d36",  # Dassault Mirage 2000C
    "SU27": "50ced2045d794dd394f7982983ffdb73",  # Sukhoi Su-27P1M
    "TU160": "3b88d49008f84bacb6436b632dc8a738",  # Tupolev Tu-160
    "VIGGEN": "1243d5ba74d3493888fbcf12312d7127",  # Saab AJSH 37 Viggen
}


def get_json(url, token=None):
    req = urllib.request.Request(url, headers={"Authorization": f"Token {token}"} if token else {})
    with urllib.request.urlopen(req, timeout=60) as r:
        return json.load(r)


def main(argv):
    if not argv:
        sys.exit(__doc__)
    out = argv[0]
    token = os.environ.get("SKETCHFAB_TOKEN")
    if "--token-file" in argv:
        with open(argv[argv.index("--token-file") + 1]) as f:
            token = f.read().strip()
    if not token:
        sys.exit("no token: set SKETCHFAB_TOKEN or pass --token-file FILE")
    os.makedirs(out, exist_ok=True)
    meta = {}
    for name, uid in SOURCES.items():
        m = get_json(API + uid)
        meta[name] = {"uid": uid, "name": m["name"], "author": m["user"]["username"],
                      "license": m["license"]["label"], "url": m["viewerUrl"]}
        if m["license"]["slug"] != "cc0":
            print(f"{name}: licence is now {m['license']['label']}, skipped")
            continue
        path = os.path.join(out, f"{name}.glb")
        if os.path.exists(path):
            continue
        d = get_json(API + uid + "/download", token)
        if "glb" not in d:
            print(f"{name}: no .glb offered, skipped")
            continue
        urllib.request.urlretrieve(d["glb"]["url"], path)
        print(f"{name}: {os.path.getsize(path) // 1024} KiB")
        time.sleep(0.5)
    with open(os.path.join(out, "sources.json"), "w") as f:
        json.dump(meta, f, indent=1, ensure_ascii=False)


if __name__ == "__main__":
    main(sys.argv[1:])
