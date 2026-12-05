All comments are for napoleonic rules:
- In game select menu napoleonic rules should also select the map
- Armies over the forage limit should have a red warning glow/outline
- outside of battles, i.e. purchases and plain movement should have an undo option, however undo stack should be cleared after commiting to battle (i.e at the first attack)
- points left to spend should be in a large and clear font
- unclear what the (max x) suffix for cav and arty are for?
- score table should have Nation in bold, personality in smaller font
- score table doesn't need cards column for napoleonic mode
- score table should indicate minors not through text but from making the name a smaller greyer font
- rules modal has raw markdown no styling
- log should scroll top bottom as new logs are written
- log should show round number not turn (increases per player so second round for France is already turn 13)
- no ability to move between garrison and army (it makes attacks difficult a territory will show 12 but then you find 6 army 6 in garrison)
- unlike standard risk garrisons troops should be able to move 1
- with above two points, instead of an end of turn move, it should all be condense into a phase of move and attacks...
- unlike standard risk provinces should be allowed to go down to zero troops (more like shogun)
- don't count minor players to the player count
- end attacks button is easy accidentally hit (thought it was for end battle, not end phase of turn!)
- "End Turn" (since end of turn move will be folded into the main pahse) button should be in bottom right screen as conventional for strategy games
- VP territories need small icon
- map layer toggle to show province income (like the forage layer)
- I like the composition bar in armies, that could also show strength, navy should also show a strength composition bar
- army counters should be larger than garrison counters
- Battle events should be larger and more prominent font and colour should be used to focus on the key numbers
- as above, battle unit members, and kills/losses should be a modal over the screen make it clear continue / retreat are the only options before the map can be used again
- open (0) makes little sense in a game, it should be "menu", and give a "save, load, surrender, main menu" modal, surrender should swap the player over to a passive AI and allow the player to watch out the rest of the game. If the game hasn't been saved it should have another are you sure yes/no?
- marshals and garrison units with no movements points should have an indicator if the player attempts to select them, and maybe darken or grey the icon a little?
- default godot grey theme UI is not very pleasing to the eye
- move and attacks should have a click drag option
- while clicked the currently selected army should move with the mouse like a counter

## playtest 2

- sea zones should be polygons as well (carry out the voronoi cells plan, then no need to show graph edges if the sea zones have shape)
- marshall level up option should also be a modal, so not missed
- marshall level ups should take effect after the turn so a marshal cannot just snowball +movement
- the level ups should be slower it should need more points spent before the abilities upgrades, I think Shogun you needed 3 level ups before a marshall could move two
- battle modal is much better, however each round of combat the text jumps around a lot, the styling should keep the text with consistent placement
- marshal battles and garrison battles should play the same (no roll 1,2,3 dice, blitz)
- animate the current round kill and loss for more focus and excitement
- separate tooltip hovers for the province and unit counter
- multiple marshals in one province should put their counters next to each other instead of stacked
- marshall should have a full surname for label instead of initials
- new game default AI should be MCTS 0.3 second
- armies at sea should have their normal counter next to the fleet label otherwise are not prominent enough
- rules modal needs to be similar, it's rules not a design document
- the game log should collapse and hide in battle round actions after it is fought
- while playing through the AI turns, the battle screen modal should show same as for the human player
- map should have a paper/parchment texture
- naval movement trails gets very cluttered, and all the ship movements for GB take a long time as it gets more an more ships (will be fixed by grouping ship in to fleets somewhat)
- GB does no naval invasion (not sure if marshal movement is merged in yet for godot branch?)

- income and forage layers should colour code province outlines to clearly indicate relative value
- winner modal should show round count not turns
- winner modal should be mid center on the map view
- ship and anchor icons should follow the faction color for better clarity (currently all icons have a red sail which is hard to see on the GB red label)
- inf, cav and art should also have icons

## playtest 3 (2026-12-05, from chat)

- battles should show dice rolling; a small starburst/animation on the dice that score hits, then those dice break apart, representing the hits on units
- marshal level-up is still not deferred: France can blitz all of Italy in turn 1
- the level-up modal shouldn't offer "decide later": the choice must be made then
- the wealth and supply layers should show those numbers larger and the unit counts smaller; supply should show supply needed vs available, so negative numbers clearly mark where there isn't enough
- units taking supply damage get a skull-and-crossbones icon (the red outline isn't enough)
- watched game: Masséna sat on Sardinia and never moved (MCTS weakness? or is keeping the last marshal safe valued?)
- the log should filter out less important events: e.g. show only marshal-vs-marshal battles, territory changes, marshals killed or captured, factions defeated
- big news (factions defeated, new minor factions created, new alliances) as a Total War-style stack of news items: click to open the full story, right-click to dismiss
- log and battle text should name unit types ("<nation> places 1 infantry on <province>")
- after surrendering and watching, the modals bug out: the diplomacy screen doesn't reflect current mood and still shows dead factions; the battle modal shows buttons that make no sense in context
- replay view: the chart tab is hidden behind the playback scrubber at the bottom; the faction table shows eliminated factions
