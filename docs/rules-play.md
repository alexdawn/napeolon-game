# How to play: Europe 1805

These are the rules as you play them in the game (the Napoleonic Europe preset). The design
notes behind them are in `rules-napoleonic.md`, `rules-naval.md` and `europe.md`.

## Goal

- Hold **victory cities** (gold stars, 1 VP each). A power holding **9 VP at the end of a
  round** wins at once (7 in the short game; the long game has no sudden death).
- Otherwise the game ends after **30 rounds**: most VP wins, then most provinces, then most units.
- Seven great powers play; the minor powers (grey) defend their homes and don't score.

## A turn

1. **Reinforce.** You get points: your provinces' income (see **Income** below), sea trade,
   subsidies, minus any reform or decay penalty. Spend them:
   - infantry **1**, cavalry **2**, artillery **3**, fleet **3**, transport **1**;
   - units appear in your provinces (a garrison holds at most **6**; the rest joins an army
     there, up to **18**);
   - **Bank the rest** keeps unspent points in your treasury for later turns.
2. **Attack and move.** In any order: march armies, attack with garrisons, sail ships, land.
   Press **Finish attacking** when done.
3. **Fortify.** Move garrison units to a neighbouring province. **End turn.**

## Armies and garrisons

- **Armies** are led by **marshals** (three per power). An army marches one
  province per march; most marshals march once a turn. Marching into an enemy province starts
  a **battle**.
- **Garrisons** are the units not in an army. They can attack a neighbour (a **battle**, as an
  army's) and move one province a turn. A province you attack from keeps one unit behind, and
  a garrison that attacked and didn't take its target can't attack or move again that turn.
- Click an army's tag (gold ring) to select it, then a green province to march or a red one to
  attack. Dragging a counter onto a target does the same.

## Fortresses

- Some provinces have **walls** (a tower by the counter, with the number of walls): the
  **Alps** (Switzerland, 3) count for **anyone** who holds them; Metz and Strasbourg, Lille,
  Magdeburg, Theresienstadt and Olmütz (Bohemia) and Komárom (Hungary) have 2 that count only
  while their **home nation** holds them (a grey tower: not in force).
- Walls fight as extra defending infantry in every battle for the province and **take the
  first hits**. They never move, attack or eat, aren't counted as losses, and are whole again
  at the next battle. The odds you are shown include them.

## Combat

- Each unit rolls a die and **hits on its value or less**:

  | unit | attack | defence |
  |---|---|---|
  | infantry | 2 | 2 |
  | cavalry | 3 | 2 |
  | artillery | 2 | 2 |

- Artillery fires a salvo before the first round. Losses are taken infantry first, cavalry last.
- **Marshal die:** in every round of an army battle (not the salvo, not the free round of a
  retreat) the attacking side's leading marshal rolls one die hitting on **3**, and a defending
  marshal one hitting on **2**. A marshal is never a casualty. The odds you are shown include it.
- **Battles** (an army or a garrison attacking) go round by round. After each round you
  **press on** or **retreat**. Retreating costs a free round of enemy fire, then **pursuit**:
  each enemy cavalry rolls two dice hitting on 3. A garrison fights from where it stands; if it
  wins, it moves in (at least its survivors, up to three, or as many as you choose).
- **Marching to the guns:** before the fight, your other armies within reach may **join**
  (they fight from where they stand and can't move again this turn). The defender's armies
  nearby join automatically when it is in danger, and its armies retreat when the battle is
  lost.
- Win and you move in with every survivor. A marshal whose army is destroyed is captured
  (back in 3 turns) or killed (a new marshal takes his place 2 turns later: see **Marshals**).

## Marshals

- Every **2 battles** a marshal wins give him a **level**, ready from your **next turn** (a
  victory can't buy an extra march in the same turn). Choose:
  - **+movement**: one more march a turn (up to 4);
  - **+supply**: a bigger forage train (+2 units fed, up to +10).
- The level-up window opens when one is ready; you can also decide later in the turn.
- A **killed** marshal is replaced 2 turns later by a **rookie**: a new commander from your
  nation's history (Ney, Beresford, Schwarzenberg, Gneisenau, Barclay de Tolly, La Romana,
  Hurshid Pasha...) with no levels and an empty army, at your largest province.

## Forage

- Every province feeds a number of units (**G** shows it). A marshal's train feeds more where
  he stands.
- At the start of your turn, each province over its limit loses a unit for every 4 over
  (rounded up). Red glow on a counter = over the limit.
- So: spread out to march, concentrate to fight, and keep moving.

## Ships

- **Fleets** fight; **transports** carry 3 units each. Ships move 2 seas a turn and sail in
  **groups**: select a sea, pick a group, click a ringed sea. Merge groups or split ships off
  for free.
- **Sea battles** start when a fleet enters a sea with enemy fleets; each fleet hits on 4+.
  Transports can only enter such a sea with a fleet in their group, and sink if it loses.
- **Loading:** a transport takes garrison units from a coast before it moves.
- **Embarking an army:** select the army and click a green sea (or the Embark button). It
  boards the group's empty transports, using its march.
- **Landing:** select the group and click a coast. On your own coast it unloads. On an enemy
  coast it is a **landing battle**: your armies on land within reach may join, and the landing
  party **can't retreat**, so it is fought to the end. Units can't land in the turn they boarded.
- **Trade seas** (English Channel, North Sea, North Atlantic, Iberian Atlantic) pay 1 a turn
  to the power whose fleets alone hold them, if it owns a coast there.

## Nations

- **Income** comes in **province points**: capitals 10, great cities and rich provinces 5,
  recruiting towns 2, every other province 1, and **+2 for each home province you hold**.
  Every **5 points make 1** to spend; the rest **carries over** to your next turn (the panel
  says e.g. "Provinces: 50 pts + 3 carried = 53 → 10, 3 carried to next turn"). **I** shows
  each province's points.
- **Treaties:** some powers start at peace (France–Prussia and Austria–Prussia, Russia with
  Austria and Prussia for 6 rounds; France–Spain and Austria–Ottomans for 4). They can't
  attack, march or land on each other's land until the treaty ends (fleets at sea still
  fight). The panel under the score table lists the treaties in force, a click on a protected
  province says why, and the log notes when one ends.
- **Subsidies:** Britain may pay points to other great powers (aimed at whoever leads).
- **Uprisings:** occupied provinces with a national spirit (Spain and Portugal, Ireland, the
  Tyrol, Serbia and its neighbours) may rise at the end of their occupier's turn: partisans take the
  province, or fight the garrison. The power they side with **liberates** it by walking in.
  A strong garrison keeps them down.
- **Reforms:** Russia starts with an income penalty (2 a turn). Paying the reform cost (6)
  removes it from the next turn (9 in 10 reforms succeed; a failed one can be tried again).
- **Decay:** Spain loses 3 a turn until it pays a reform of 15; the Ottomans lose 2 a turn to
  Janissary decay until a reform of 10.
- **Reform after defeat:** Austria and Prussia may reform once their capital falls or their
  armies are halved: a cheap reform that adds militia at once and raises income.
- **Minor powers** hold the middle of Europe; their capitals are fortresses (+3 defenders).
- Losing a home province costs you its points and its home bonus; a conqueror gains only its
  base points.

## Diplomacy

- **Offers** (once a turn to each power): peace (no attacks on each other), military access
  (armies may march through and stand in the other's land) or trade, for some rounds, with a
  payment as a sweetener. The other power answers at once.
- **Counter offers:** answering an offer you may propose other terms instead: another kind
  of treaty, fewer rounds, or a payment to you. The proposer then accepts or rejects; there
  is only one counter per offer. Computer players counter only with terms that are still good
  for you by the same rule they use themselves.
- **Breaking a treaty** costs 3 unrest and every power's goodwill.
- **Armies abroad:** with access your army may stop in the partner's land and help defend it.
  If it stands there at or over the province's forage limit while no enemy is near, the
  **host's** people resent it: the host's unrest rises by 1 each turn, and over the limit the
  host likes you less.
- **When access ends** (it runs out, or the host breaks the treaty) each of your armies in the
  host's land must choose: **leave** for your nearest province, or **stay regardless**. Staying
  is a breach of treaty (3 unrest, everyone's goodwill, every treaty with the host ends), and
  your army at once fights the host's units in that province to the end: win and the province
  is yours, lose and the army is gone. You can't stay in the host's last province.

## Keys

E finish the phase · Esc cancel · Enter confirm · S skip to your turn · G forage · I income ·
T trail · H rules · M menu · F fit the map
