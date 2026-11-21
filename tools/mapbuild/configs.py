"""Per-map configuration: sources, names, regions, projections, thresholds and manual sea lanes.

Distances are in metres in the map's planar projection.

Thresholds:
  snap        buffer tolerance used when measuring shared borders (absorbs slivers/gaps)
  min_shared  minimum shared-border length for a land edge (point contacts such as
              Four Corners give only ~2*snap, so they are rejected)
  sea_dist    territories that are not land-adjacent but whose coasts are closer than
              this get an automatic "strait" sea lane
  simplify    pre-simplification of the geometry used for adjacency (must be well under snap)
  shapes_tol  coverage simplification tolerance for the viewer shapes file
"""

US_DIVISIONS = {
    "New England": ["CT", "ME", "MA", "NH", "RI", "VT"],
    "Mid-Atlantic": ["NJ", "NY", "PA"],
    "East North Central": ["IL", "IN", "MI", "OH", "WI"],
    "West North Central": ["IA", "KS", "MN", "MO", "NE", "ND", "SD"],
    "South Atlantic": ["DE", "FL", "GA", "MD", "NC", "SC", "VA", "WV"],
    "East South Central": ["AL", "KY", "MS", "TN"],
    "West South Central": ["AR", "LA", "OK", "TX"],
    "Mountain": ["AZ", "CO", "ID", "MT", "NV", "NM", "UT", "WY"],
    "Pacific": ["AK", "CA", "HI", "OR", "WA"],
}

US = {
    "id": "us-states",
    "name": "United States",
    "loader": "shp",
    "key_field": "STUSPS",
    "name_field": "NAME",
    "src_crs": "EPSG:4269",
    "crs": "EPSG:5070",  # CONUS Albers equal-area
    "regions": US_DIVISIONS,
    # DC is merged into Maryland (it was carved out of Maryland and is enclosed by MD/VA).
    "merge": {"DC": "MD"},
    "drop": ["PR", "VI", "GU", "MP", "AS"],
    # Alaska and Hawaii are drawn as insets (bottom left); adjacency and lane distances use
    # their true CONUS-Albers positions.
    "insets": {
        "AK": {"crs": "EPSG:3338", "width_frac": 0.24, "left_frac": 0.0, "bottom_frac": -0.02},
        "HI": {"crs": "ESRI:102007", "width_frac": 0.12, "left_frac": 0.25, "bottom_frac": 0.0},
    },
    "snap": 300.0,
    "min_shared": 5000.0,
    "sea_dist": 8000.0,
    "simplify": 50.0,
    "shapes_tol": 4000.0,
    "manual_lanes": [
        ("AK", "WA", "Inside Passage: Seattle to Southeast Alaska, the historic sea route to Alaska"),
        ("HI", "CA", "Pacific crossing: San Francisco/Los Angeles to Honolulu"),
    ],
    "exclude_edges": [],
    "doubtful": [
        ("NY", "RI", "Water boundary only in Block Island Sound (no land contact); kept as a narrow-water lane if present."),
    ],
}

GB_REGIONS = {
    "Highlands and Islands": ["Shetland", "Orkney", "Caithness", "Sutherland", "Ross and Cromarty",
                              "Inverness-shire", "Nairn", "Argyllshire", "Buteshire"],
    "North-East and Central Scotland": ["Banffshire", "Aberdeenshire", "Kincardineshire", "Angus",
                                        "Perthshire", "Fife", "Kinross-shire", "Clackmannanshire",
                                        "Stirlingshire"],
    "Scottish Lowlands": ["Dunbartonshire", "Renfrewshire", "Lanarkshire", "Ayrshire", "West Lothian",
                          "Midlothian", "East Lothian", "Peeblesshire", "Selkirkshire", "Roxburghshire",
                          "Berwickshire", "Dumfriesshire", "Kirkcudbrightshire", "Wigtownshire"],
    "Wales": ["Anglesey", "Carnarvonshire", "Denbighshire", "Flintshire", "Merionethshire",
              "Montgomeryshire", "Cardiganshire", "Radnorshire", "Brecknockshire", "Pembrokeshire",
              "Carmarthenshire", "Glamorgan", "Monmouthshire"],
    "The North": ["Northumberland", "Cumberland", "Westmorland", "Durham", "Yorkshire", "Lancashire",
                  "Cheshire"],
    "The Midlands": ["Derbyshire", "Nottinghamshire", "Lincolnshire", "Leicestershire", "Rutland",
                     "Northamptonshire", "Staffordshire", "Shropshire", "Herefordshire",
                     "Worcestershire", "Warwickshire"],
    "East Anglia": ["Norfolk", "Suffolk", "Cambridgeshire", "Huntingdonshire", "Essex"],
    "The South West": ["Cornwall", "Devon", "Somerset", "Dorset", "Wiltshire", "Gloucestershire"],
    "Home Counties": ["Kent", "Sussex", "Surrey", "Middlesex", "Hampshire", "Berkshire",
                      "Oxfordshire", "Buckinghamshire", "Hertfordshire", "Bedfordshire"],
}

GB = {
    "id": "gb-historic-counties",
    "name": "Historic Counties of Great Britain",
    "loader": "shp",
    "key_field": "NAME",
    "name_field": "NAME",
    "src_crs": "EPSG:27700",
    "crs": "EPSG:27700",  # British National Grid
    "regions": GB_REGIONS,
    # Scottish counties of cities are folded back into their parent shires.
    "merge": {"Dundee": "Angus", "Aberdeen": "Aberdeenshire", "Glasgow": "Lanarkshire",
              "Edinburgh": "Midlothian"},
    "rename": {"Peebleshire": "Peeblesshire"},
    "drop": [],
    "snap": 60.0,
    "min_shared": 1000.0,
    "sea_dist": 8000.0,
    "simplify": 15.0,
    "shapes_tol": 600.0,
    "manual_lanes": [
        ("Shetland", "Orkney", "Fair Isle channel: Shetland's only link (Fair Isle to North Ronaldsay ~40 km)"),
        ("Kirkcudbrightshire", "Cumberland", "Solway Firth crossing"),
        ("Devon", "Glamorgan", "Bristol Channel crossing (Ilfracombe to Swansea steamer route)"),
    ],
    "exclude_edges": [],
    "doubtful": [
        ("Kent", "Middlesex", "Boundaries meet only along the Thames midline (Deptford/Greenwich opposite Poplar); a river crossing rather than a land border. Kept."),
        ("Kent", "Essex", "Border lies in the Thames estuary (Gravesend-Tilbury); kept as a land edge, as in the source."),
        ("Surrey", "Buckinghamshire", "Short Thames-side contact at Wraysbury/Runnymede; genuine but short."),
        ("Leicestershire", "Staffordshire", "Short (about 2 km) but genuine border near Measham/Netherseal."),
        ("Glamorgan", "Gloucestershire", "Only a point contact in the Severn estuary; correctly rejected."),
        ("Monmouthshire", "Somerset", "Severn estuary is narrow (~3 km) but the crossing line runs over Gloucestershire's estuary area; no lane. Monmouthshire reaches England by land via Gloucestershire and Herefordshire."),
    ],
}

JP_NAMES = {
    "陸奥": "Mutsu", "出羽": "Dewa", "常陸": "Hitachi", "上総": "Kazusa", "下総": "Shimōsa",
    "安房": "Awa (Bōsō)", "上野": "Kōzuke", "下野": "Shimotsuke", "武蔵": "Musashi", "相模": "Sagami",
    "伊豆": "Izu", "佐渡": "Sado", "越後": "Echigo", "越中": "Etchū", "能登": "Noto", "加賀": "Kaga",
    "越前": "Echizen", "甲斐": "Kai", "信濃": "Shinano", "飛騨": "Hida", "駿河": "Suruga",
    "遠江": "Tōtōmi", "三河": "Mikawa", "尾張": "Owari", "美濃": "Mino", "伊勢": "Ise", "志摩": "Shima",
    "伊賀": "Iga", "若狭": "Wakasa", "近江": "Ōmi", "山城": "Yamashiro", "大和": "Yamato", "紀伊": "Kii",
    "河内": "Kawachi", "摂津": "Settsu", "和泉": "Izumi", "播磨": "Harima", "備前": "Bizen",
    "備中": "Bitchū", "備後": "Bingo", "美作": "Mimasaka", "安芸": "Aki", "丹波": "Tanba", "丹後": "Tango",
    "但馬": "Tajima", "因幡": "Inaba", "伯耆": "Hōki", "出雲": "Izumo", "隠岐": "Oki", "石見": "Iwami",
    "周防": "Suō", "長門": "Nagato", "淡路": "Awaji", "阿波": "Awa (Shikoku)", "讃岐": "Sanuki",
    "伊予": "Iyo", "土佐": "Tosa", "豊前": "Buzen", "豊後": "Bungo", "壱岐": "Iki", "対馬": "Tsushima",
    "筑前": "Chikuzen", "筑後": "Chikugo", "肥前": "Hizen", "肥後": "Higo", "日向": "Hyūga",
    "大隅": "Ōsumi", "薩摩": "Satsuma",
}

JP_REGIONS = {
    "Kinai": ["山城", "大和", "河内", "和泉", "摂津"],
    "Tōkaidō": ["伊賀", "伊勢", "志摩", "尾張", "三河", "遠江", "駿河", "伊豆", "甲斐", "相模", "武蔵",
               "安房", "上総", "下総", "常陸"],
    "Tōsandō": ["近江", "美濃", "飛騨", "信濃", "上野", "下野", "陸奥", "出羽"],
    "Hokurikudō": ["若狭", "越前", "加賀", "能登", "越中", "越後", "佐渡"],
    "San'indō": ["丹波", "丹後", "但馬", "因幡", "伯耆", "出雲", "石見", "隠岐"],
    "San'yōdō": ["播磨", "美作", "備前", "備中", "備後", "安芸", "周防", "長門"],
    "Nankaidō": ["紀伊", "淡路", "阿波", "讃岐", "伊予", "土佐"],
    "Saikaidō": ["筑前", "筑後", "豊前", "豊後", "肥前", "肥後", "日向", "大隅", "薩摩", "壱岐", "対馬"],
}

JP = {
    "id": "japan-provinces",
    "name": "Provinces of Japan",
    "loader": "geojson",
    "key_field": "name",
    "name_field": "name",
    "src_crs": "EPSG:4326",
    # Albers equal-area tuned to Honshu-Kyushu-Shikoku.
    "crs": "+proj=aea +lat_0=35 +lon_0=135.5 +lat_1=32 +lat_2=40 +datum=WGS84 +units=m +no_defs",
    "regions": JP_REGIONS,
    "names": JP_NAMES,
    # The source splits Mutsu and Dewa into their 1869 (Meiji) subdivisions; merge back to
    # the classical 68 provinces.
    "merge": {"陸中": "陸奥", "陸前": "陸奥", "岩代": "陸奥", "磐城": "陸奥", "羽前": "出羽", "羽後": "出羽"},
    "drop": [],
    # Drop far-off islets so the map frame stays on the main islands (lon/lat box).
    "clip_lonlat": (128.5, 30.0, 142.5, 41.7),
    "snap": 150.0,
    "min_shared": 2000.0,
    "sea_dist": 16000.0,
    "simplify": 40.0,
    "shapes_tol": 1500.0,
    "manual_lanes": [
        ("佐渡", "越後", "Sado to Niigata/Teradomari crossing (~32 km)"),
        ("隠岐", "出雲", "Oki to Mihonoseki/Izumo, the historic exile route (~45 km)"),
        ("隠岐", "伯耆", "Oki to Hōki (Sakai) crossing"),
        ("対馬", "壱岐", "Tsushima to Iki, the classic route to the continent (~50 km)"),
        ("紀伊", "阿波", "Kii Channel (Wakayama to Tokushima), Nankaidō main road crossing"),
        ("志摩", "三河", "Irago Strait (Toba to Irago)"),
    ],
    "exclude_edges": [],
    "doubtful": [
        ("備前", "讃岐", "Bizen-Sanuki: counted as a short land border because the source divides Ishima island between them; effectively an Inland Sea crossing."),
        ("武蔵", "下野", "Musashi-Shimotsuke: short (~4 km) border near the Tone/Watarase confluence; genuine."),
        ("日向", "薩摩", "Hyūga-Satsuma: short (~4 km) border in the Kirishima uplands; genuine."),
        ("陸奥", "出羽", "Mutsu and Dewa are very large single territories (the source's 1869 split into 5 + 2 is merged back to the classical 68)."),
    ],
}

CONFIGS = {c["id"]: c for c in (US, GB, JP)}
