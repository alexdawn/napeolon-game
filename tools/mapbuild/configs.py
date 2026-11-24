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

# Europe: Natural Earth admin-1 units (public domain) aggregated into territories named after
# historical provinces and lands of the Napoleonic period. Boundaries are modern
# (Natural Earth 5.1.1); only the grouping and names are historically flavoured.
# Selectors: "a0:ISO3" whole country, "rg:ISO3:Region" by NE region field, "a1:CODE" by
# iso_3166_2 (see build.load_groups).
_RO_TRANSYLVANIA = ["SM", "BH", "AR", "TM", "CS", "HD", "AB", "CJ", "SJ", "MM", "BN", "MS", "HR",
                    "CV", "BV", "SB"]
_RO_MOLDAVIA = ["SV", "BT", "IS", "NT", "BC", "VS", "GL", "VN"]
_RO_WALLACHIA = ["MH", "GJ", "DJ", "VL", "OT", "AG", "TR", "DB", "GR", "PH", "B", "IF", "BZ", "IL",
                 "CL", "BR", "CT", "TL"]
_UA_KYIV_VOLHYNIA = ["07", "56", "18", "32", "30", "74", "46", "61", "26", "21", "77", "68", "05", "71"]
_UA_STEPPE = ["51", "48", "65", "35", "53", "59", "63", "12", "23", "14", "09", "43", "40"]
_TR_ANATOLIA = ["17", "10", "16", "77", "41", "54", "11", "35", "45", "09", "48", "20", "64", "43"]


def _a1(prefix, codes):
    return [f"a1:{prefix}-{c}" for c in codes]


EU_GROUPS = {
    # British Isles
    "Scotland": ["rg:GBR:Highlands and Islands", "rg:GBR:North Eastern", "rg:GBR:Eastern",
                 "rg:GBR:South Western"],
    "Ireland": ["a0:IRL", "rg:GBR:Northern Ireland"],
    "Wales": ["rg:GBR:East Wales", "rg:GBR:West Wales and the Valleys"],
    "Northern England": ["rg:GBR:North East", "rg:GBR:North West", "rg:GBR:Yorkshire and the Humber",
                         "a0:IMN"],
    "Southern England": ["rg:GBR:East Midlands", "rg:GBR:West Midlands", "rg:GBR:East",
                         "rg:GBR:Greater London", "rg:GBR:South East", "rg:GBR:South West"],
    # Iberia and Morocco
    "Portugal": _a1("PT", ["01", "02", "03", "04", "05", "06", "07", "08", "09", "10", "11", "12",
                           "13", "14", "15", "16", "17", "18"]),
    "León and Galicia": ["rg:ESP:Galicia", "rg:ESP:Asturias", "rg:ESP:Cantabria",
                         "rg:ESP:Castilla y León"],
    "Aragon and Catalonia": ["rg:ESP:País Vasco", "rg:ESP:Foral de Navarra", "rg:ESP:La Rioja",
                             "rg:ESP:Aragón", "rg:ESP:Cataluña", "rg:ESP:Valenciana",
                             "rg:ESP:Islas Baleares", "rg:ESP:Murcia", "a0:AND"],
    "New Castile": ["rg:ESP:Madrid", "rg:ESP:Castilla-La Mancha", "rg:ESP:Extremadura"],
    "Andalusia": ["rg:ESP:Andalucía", "a0:GIB"],
    "Morocco": _a1("MA", ["01", "02", "03", "05", "07", "08"]),
    # France
    "Brittany and Normandy": ["rg:FRA:Bretagne", "rg:FRA:Pays de la Loire", "rg:FRA:Normandie"],
    "Île-de-France and Picardy": ["rg:FRA:Île-de-France", "rg:FRA:Hauts-de-France",
                                  "rg:FRA:Centre-Val de Loire"],
    "Champagne and Lorraine": ["rg:FRA:Grand Est"],
    "Burgundy and Lyonnais": ["rg:FRA:Bourgogne-Franche-Comté", "rg:FRA:Auvergne-Rhône-Alpes"],
    "Aquitaine": ["rg:FRA:Nouvelle-Aquitaine"],
    "Languedoc": ["rg:FRA:Occitanie"],
    "Provence and Corsica": ["rg:FRA:Provence-Alpes-Côte-d'Azur", "rg:FRA:Corse", "a0:MCO"],
    # Rhine and Low Countries
    "Holland": ["a0:NLD"],
    "Brabant and Flanders": ["a0:BEL", "a0:LUX"],
    "Westphalia and Hanover": _a1("DE", ["NW", "NI", "HB", "HH", "SH", "HE"]),
    "Baden and the Palatinate": _a1("DE", ["BW", "RP", "SL"]),
    "Bavaria": ["a1:DE-BY"],
    "Switzerland": ["a0:CHE", "a0:LIE"],
    # Prussia and Poland
    "Brandenburg": _a1("DE", ["BE", "BB", "MV"]),
    "Saxony": _a1("DE", ["SN", "TH", "ST"]),
    "Pomerania and Posen": _a1("PL", ["ZP", "PM", "KP", "LB", "WP"]),
    "Silesia": _a1("PL", ["DS", "OP", "SL"]),
    "East Prussia": _a1("PL", ["WN", "PD"]) + ["a1:RU-KGD"],
    "Warsaw": _a1("PL", ["MZ", "LD", "SK", "LU", "MA", "PK"]),
    # Habsburg lands
    "Austria": ["a0:AUT"],
    "Bohemia": ["a0:CZE"],
    "Hungary": ["a0:HUN", "a0:SVK"],
    "Transylvania": _a1("RO", _RO_TRANSYLVANIA),
    "Illyria": ["a0:SVN", "a0:HRV", "a0:BIH"],
    # Italy
    "Piedmont": ["rg:ITA:Piemonte", "rg:ITA:Valle d'Aosta", "rg:ITA:Liguria"],
    "Lombardy-Venetia": ["rg:ITA:Lombardia", "rg:ITA:Veneto", "rg:ITA:Friuli-Venezia Giulia",
                         "rg:ITA:Trentino-Alto Adige"],
    "Tuscany": ["rg:ITA:Toscana", "rg:ITA:Emilia-Romagna", "a0:SMR"],
    "Papal States": ["rg:ITA:Lazio", "rg:ITA:Umbria", "rg:ITA:Marche", "rg:ITA:Abruzzo",
                     "rg:ITA:Molise", "a0:VAT"],
    "Naples": ["rg:ITA:Campania", "rg:ITA:Apulia", "rg:ITA:Basilicata", "rg:ITA:Calabria"],
    "Sicily": ["rg:ITA:Sicily", "a0:MLT"],
    "Sardinia": ["rg:ITA:Sardegna"],
    # Nordic kingdoms
    "Denmark": ["a0:DNK"],
    "Norway": ["a0:NOR"],
    "Sweden": ["a0:SWE"],
    "Finland": ["a0:FIN", "a0:ALD"],
    # Russian Empire
    "Livonia": ["a0:EST", "a0:LVA"],
    "Lithuania": ["a0:LTU"],
    "White Russia": ["a0:BLR"],
    "Ingria": _a1("RU", ["LEN", "SPE", "NGR", "PSK", "KR"]),
    "Muscovy": _a1("RU", ["MOW", "MOS", "TVE", "SMO", "KLU", "TUL", "BRY", "ORL", "KRS", "BEL"]),
    "Kyiv and Volhynia": _a1("UA", _UA_KYIV_VOLHYNIA),
    "Crimea and the Steppe": _a1("UA", _UA_STEPPE),
    # Ottoman Empire
    "Moldavia": _a1("RO", _RO_MOLDAVIA) + ["a0:MDA"],
    "Wallachia": _a1("RO", _RO_WALLACHIA),
    "Serbia": ["a0:SRB", "a0:KOS", "a0:MNE"],
    "Albania and Epirus": ["a0:ALB", "a1:GR-D"],
    "Macedonia": ["a0:MKD", "a1:GR-B", "a1:GR-C", "a1:GR-A", "a1:GR-69"],
    "Greece": _a1("GR", ["E", "H", "A1", "J", "G", "F", "M", "L", "K"]),
    "Rumelia": ["a0:BGR"] + _a1("TR", ["22", "39", "59", "34"]),
    "Anatolia": _a1("TR", _TR_ANATOLIA),
}

EU_REGIONS = {
    "British Isles": ["Scotland", "Ireland", "Wales", "Northern England", "Southern England"],
    "Iberia and Morocco": ["Portugal", "León and Galicia", "Aragon and Catalonia", "New Castile",
                           "Andalusia", "Morocco"],
    "France": ["Brittany and Normandy", "Île-de-France and Picardy", "Champagne and Lorraine",
               "Burgundy and Lyonnais", "Aquitaine", "Languedoc", "Provence and Corsica"],
    "Rhine and Low Countries": ["Holland", "Brabant and Flanders", "Westphalia and Hanover",
                                "Baden and the Palatinate", "Bavaria", "Switzerland"],
    "Prussia and Poland": ["Brandenburg", "Saxony", "Pomerania and Posen", "Silesia",
                           "East Prussia", "Warsaw"],
    "Habsburg Lands": ["Austria", "Bohemia", "Hungary", "Transylvania", "Illyria"],
    "Italy": ["Piedmont", "Lombardy-Venetia", "Tuscany", "Papal States", "Naples", "Sicily",
              "Sardinia"],
    "Nordic Kingdoms": ["Denmark", "Norway", "Sweden", "Finland"],
    "Russian Empire": ["Livonia", "Lithuania", "White Russia", "Ingria", "Muscovy",
                       "Kyiv and Volhynia", "Crimea and the Steppe"],
    "Ottoman Empire": ["Moldavia", "Wallachia", "Serbia", "Albania and Epirus", "Macedonia",
                       "Greece", "Rumelia", "Anatolia"],
}

# Forage limits (armies a territory feeds) for the forage ruleset, docs/rules-napoleonic.md.
# Hand-set from climate, population density c. 1800 and arable land; same scale as the
# default formula (base 3 + region-bonus share, about 4): 7 = the richest farmland of the
# period, 2 = land where large armies starve. (value, reason)
EU_FORAGE = {
    "Ireland": (5, "densely peopled (about 5 million), potatoes and grain; wet"),
    "Northern England": (5, "dense, industrialising towns; upland pasture in the Pennines"),
    "Scotland": (3, "Lowlands farmed, Highlands thinly peopled on poor soils"),
    "Southern England": (7, "the richest farmland and densest countryside of the isles, London market"),
    "Wales": (3, "upland pasture, thin population"),
    "Andalusia": (4, "fertile Guadalquivir valley, but dry hot summers"),
    "Aragon and Catalonia": (4, "Catalonia rich and populous, Aragon arid"),
    "León and Galicia": (3, "poor uplands; Galicia crowded but subsistence farming"),
    "Morocco": (3, "semi-arid, little surplus within reach of an army"),
    "New Castile": (2, "the meseta: dry, empty and poor, where large armies starve"),
    "Portugal": (4, "coastal farming and the Lisbon region; poor interior"),
    "Aquitaine": (5, "Garonne valley grain and wine"),
    "Brittany and Normandy": (6, "Normandy's rich pasture and grain (Brittany poorer)"),
    "Burgundy and Lyonnais": (6, "Saône valley grain and wine, dense"),
    "Champagne and Lorraine": (6, "open grain plains, the invasion route into France"),
    "Languedoc": (4, "dry Mediterranean, vines more than grain"),
    "Provence and Corsica": (3, "dry and mountainous"),
    "Île-de-France and Picardy": (7, "the Paris basin, France's richest grain land"),
    "Baden and the Palatinate": (6, "upper Rhine valley, dense and fertile"),
    "Bavaria": (5, "Danube farmland"),
    "Brabant and Flanders": (7, "the most densely peopled and intensively farmed land in Europe"),
    "Holland": (6, "very dense and rich, if food-importing"),
    "Switzerland": (3, "the Alps: little grain, narrow valleys"),
    "Westphalia and Hanover": (5, "mixed farming; heath and moor in the north"),
    "Brandenburg": (4, "sandy soils, the 'sandbox of the Holy Roman Empire'"),
    "East Prussia": (4, "grain exporter, but sparsely peopled"),
    "Pomerania and Posen": (4, "grain plains, thin settlement"),
    "Saxony": (6, "dense, fertile and industrious"),
    "Silesia": (5, "dense, fertile Oder valley"),
    "Warsaw": (3, "poor peasantry, bad roads, mud; the hungry winter campaign of 1806-07"),
    "Austria": (5, "Danube valley and Vienna"),
    "Bohemia": (6, "fertile and dense"),
    "Hungary": (5, "the great plain's grain, but sparse"),
    "Illyria": (3, "karst uplands"),
    "Transylvania": (3, "uplands and forest"),
    "Lombardy-Venetia": (7, "the irrigated Po valley, Italy's richest land"),
    "Naples": (5, "fertile Campania, poor interior"),
    "Papal States": (4, "Apennines, with fertile Romagna"),
    "Piedmont": (5, "upper Po valley, Alpine fringe"),
    "Sardinia": (2, "poor and malarial"),
    "Sicily": (4, "grain island, large estates"),
    "Tuscany": (5, "intensively farmed hills"),
    "Denmark": (5, "grain and cattle"),
    "Finland": (2, "forest and lakes, thinly peopled, short summers"),
    "Norway": (2, "mountains and fjords, imported grain"),
    "Sweden": (3, "thin settlement outside the south"),
    "Crimea and the Steppe": (3, "steppe, newly settled"),
    "Ingria": (3, "St Petersburg on forest and marsh, poor soils"),
    "Kyiv and Volhynia": (4, "black earth, but sparsely peopled"),
    "Lithuania": (3, "forest and poor roads; the starving advance of 1812"),
    "Livonia": (3, "forest and marsh, grain exported through Riga"),
    "Muscovy": (4, "the populous core, on poor soils with long winters"),
    "White Russia": (3, "forest and marsh"),
    "Albania and Epirus": (2, "mountains, subsistence farming"),
    "Anatolia": (3, "dry plateau, coastal plains far apart"),
    "Greece": (3, "rocky, little grain"),
    "Macedonia": (3, "uplands and coastal plains"),
    "Moldavia": (4, "grain lands"),
    "Rumelia": (4, "Thracian plains, Istanbul"),
    "Serbia": (3, "forested uplands"),
    "Wallachia": (4, "Danube plain grain"),
}

EU = {
    "id": "europe-napoleonic",
    "name": "Napoleonic Europe",
    "loader": "groups",
    "groups": EU_GROUPS,
    "group_fields": {"a0": "adm0_a3", "a1": "iso_3166_2", "rg": "region", "name": "name"},
    "src_crs": "EPSG:4326",
    "crs": "EPSG:3035",  # ETRS89 / LAEA Europe (equal-area)
    "regions": EU_REGIONS,
    "forage": {k: v for k, (v, _) in EU_FORAGE.items()},
    # Keep the European frame: drops Svalbard, Bouvet, Azores/Madeira/Canaries (not selected
    # anyway) and anything far outside the map.
    "clip_lonlat": (-11.0, 32.0, 41.5, 71.5),
    # Jan Mayen is part of Nordland county in the source; remove it.
    "erase_lonlat": [(-10.0, 70.5, -7.0, 71.5)],
    "snap": 500.0,
    "min_shared": 15000.0,
    "sea_dist": 40000.0,
    "simplify": 100.0,
    "shapes_tol": 4000.0,
    "manual_lanes": [
        ("Ireland", "Wales", "Irish Sea: Dublin–Holyhead packet, the mail route after the 1801 Union"),
        ("Southern England", "Brittany and Normandy", "English Channel: Portsmouth/Plymouth to Le Havre, Cherbourg and Brest"),
        ("Southern England", "Holland", "North Sea: Harwich–Hellevoetsluis packet"),
        ("Denmark", "Norway", "Skagerrak: Skagen–Kristiansand; Denmark–Norway were one realm until 1814"),
        ("Sweden", "Brandenburg", "Southern Baltic: Ystad–Stralsund, the link to Swedish Pomerania (Swedish until 1815)"),
        ("Finland", "Livonia", "Gulf of Finland: Helsinki–Reval (Tallinn), about 80 km port to port (about 45 km between the outer islands)"),
        ("Sardinia", "Piedmont", "Ligurian Sea: Cagliari–Genoa (long, ~300 km, kept for history and to give Sardinia a second link); the Savoy court sat in Cagliari 1799–1814"),
        ("Naples", "Albania and Epirus", "Strait of Otranto: Otranto–Vlorë, about 75 km"),
        ("Papal States", "Illyria", "Adriatic: Ancona–Zara (Zadar) crossing"),
    ],
    "exclude_edges": [],
    "doubtful": [
        ("Rumelia", "Anatolia", "Bosporus/Sea of Marmara: a land edge, not a sea lane, because Istanbul province (in Rumelia) spans both shores of the Bosporus and borders Kocaeli."),
        ("Macedonia", "Anatolia", "Automatic strait (~25 km) between Samothrace (Greek Thrace) and Imbros/Gökçeada (Çanakkale), at the mouth of the Dardanelles. Kept."),
        ("Anatolia", "Greece", "Automatic strait (~2 km): the eastern Aegean islands (Lesbos, Chios, Samos, Kos, Rhodes) lie off the Anatolian coast. Kept."),
        ("Baden and the Palatinate", "Austria", "Meet only across Lake Constance (no land border); correctly rejected as a near miss."),
        ("Bavaria", "Switzerland", "Meet only across Lake Constance; correctly rejected."),
        ("Morocco", "Andalusia", "Strait of Gibraltar is Morocco's only link (degree 1), like a classic one-entry corner."),
        ("Sicily", "Naples", "Strait of Messina is Sicily's only link (degree 1). Malta is merged into Sicily."),
        ("Crimea and the Steppe", "Crimea and the Steppe", "Natural Earth 5.1.1 files Crimea and Sevastopol under adm0 RUS with iso_3166_2 UA-43/UA-40; they are selected by iso code and grouped with the southern Ukrainian oblasts (historically the Taurida and New Russia governorates)."),
        ("East Prussia", "East Prussia", "Includes Russia's Kaliningrad oblast (the core of historical East Prussia) together with Poland's Warmia-Masuria and Podlaskie."),
    ],
}

CONFIGS = {c["id"]: c for c in (US, GB, JP, EU)}
