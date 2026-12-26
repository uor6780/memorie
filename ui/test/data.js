/* Fictional projects for the interface tests. The format is described in ../format.js. */
window.MEMORIE_USER = 'Alex';
window.MEMORIE_AGENTS = [{id: 'claude', name: 'Claude Code', scope: 'project', detected: true}, {id: 'codex', name: 'Codex', scope: 'project', detected: true}, {id: 'cursor', name: 'Cursor', scope: 'project', detected: true}, {id: 'gemini', name: 'Gemini CLI', scope: 'project', detected: false}, {id: 'zed', name: 'Zed', scope: 'project', detected: false}, {id: 'cline', name: 'Cline', scope: 'manual', detected: false}];
window.MEMORIE_CONNECT = {agents: (() => { const L = 'memorie', json = (key, extra) => ({kind: 'settings', text: JSON.stringify({[key]: {memorie: {...extra, command: '/Users/you/.memorie/bin/memorie', args: ['mcp']}}}, null, 2)}), run = text => ({kind: 'command', text}), file = (m, f) => ({...m, file: f});
  return [['claude','Claude Code',true,run(`claude mcp add --scope user memorie -- ${L} mcp`)], ['codex','Codex',true,run(`codex mcp add memorie -- ${L} mcp`)], ['cursor','Cursor',true,file(json('mcpServers'),'~/.cursor/mcp.json')], ['vscode','VS Code Copilot',false,run(`code --add-mcp '{"name":"memorie","command":"/Users/you/.memorie/bin/memorie","args":["mcp"]}'`)], ['gemini','Gemini CLI',false,run(`gemini mcp add --scope user memorie ${L} mcp`)], ['opencode','OpenCode',false,file(json('mcp',{type: 'local'}),'~/.config/opencode/opencode.json')], ['zed','Zed',false,file(json('context_servers'),'~/.config/zed/settings.json')], ['copilot-cli','Copilot CLI',false,file(json('mcpServers'),'~/.copilot/mcp-config.json')],
    ...[['windsurf','Windsurf (Devin Desktop)'],['cline','Cline'],['roo','Roo Code'],['kilo','Kilo Code'],['junie','Junie'],['amp','Amp'],['goose','Goose'],['qwen','Qwen Code'],['kiro','Kiro'],['continue','Continue'],['warp','Warp'],['droid','Factory Droid'],['antigravity','Antigravity'],['other','Any other agent']].map(a => [...a, false, json('mcpServers')])]
    .map(([id, name, detected, manual]) => ({id, name, detected, installed: false, auto: ['roo','continue'].includes(id) ? '' : `memorie install${id === 'other' ? '' : ' '+id}`, manual})); })()};
window.MEMORIE = [
{ id: 'driftmap', kind: 'repo', name: 'driftmap', cut: 62, spent: 81800, saved: 48200, savedBy: [31000, 20000, 1200, -4000], root: 'Work/driftmap', connected: {claude: true, codex: false}, sizes: {'': '1.4 MB', src: '620 KB', 'src/sync': '66 KB', server: '48 KB', docs: '22 KB', tests: '340 KB'}, used: {minutes: 12, by: 'codex'},
  failing: [{path: 'src/sync/engine.ts', line: 84, message: 'Type <number> is not assignable to type Date', command: 'npm run check'}, {path: 'src/sync/engine.ts', line: 91, message: 'Object is possibly undefined', command: 'npm run check'}, {path: 'src/ui/Downloads.tsx', line: 12, message: 'Missing prop areaSize', command: 'npm run check'}, {path: 'tests/sync.test.ts', line: 40, message: 'Expected 3 sent changes, received 2', command: 'npm test'}, {path: 'tests/sync.test.ts', line: null, message: 'Batch test fails after a retry', command: 'npm test'}, {path: '', line: null, message: 'Cannot find module db-client', command: 'npm run build'}],
  purposes: [{subject: 'project', purpose: 'Trail map that works without a connection', author: 'claude', old: false}, {subject: 'folder:src/sync', purpose: 'Sends edits when the signal returns', author: 'codex', old: false}, {subject: 'file:src/sync/engine.ts', purpose: 'Decides what to send, and when to try again', author: 'claude', old: false}, {subject: 'file:src/sync/queue.ts', purpose: 'Keeps unsent edits on disk', author: 'cursor', old: true}],
  relations: [{from: 'src/sync/engine.ts', to: 'src/sync/queue.ts', kind: 'uses', why: 'An edit is only sent once it is safe on disk', author: 'codex'}, {from: 'folder:server', to: 'file:src/sync/client.ts', kind: 'related', why: 'Both sides share the same routes', author: 'claude'}],
  flows: [{name: 'Record a walk', steps: [{path: 'src/ui/Recorder.tsx', does: 'Starts the recording'}, {path: 'src/trails/record.ts', does: 'Collects the points'}, {path: 'src/sync/queue.ts', does: 'Keeps them on disk'}, {path: 'src/sync/engine.ts', does: 'Sends them'}], why: 'Nothing is lost without a signal', author: 'claude'}], raw: `
README.md|9|2.2 KB|14|Y|2900|Rewrote the setup steps for a clean machine|main.ts architecture.md
package.json|3|1.8 KB|21|X|1500|Pinned the build tool to the current major|build.ts
tsconfig.json|1|882 B|4|C|21000|Turned on strict index access|
.gitignore|1|193 B|3|Y|40000|Ignored downloaded tile packs|
CHANGELOG.md|3|1.9 KB|18|X|1500|Added the notes for version 0.9|
CLAUDE.md|12|12 KB|19|Y|1100|Listed the commands that must pass|
AGENTS.md|7|6.7 KB|11|Y|4300|Told agents to run the sync tests before finishing|testing.md
src/main.ts|11|5.5 KB|26|C|180|Starts the map before the first sync finishes|renderer.ts engine.ts store.ts Shell.tsx
src/config.ts|3|4.6 KB|9|X|5800|Moved the tile limits out of the renderer|limits.json
src/map/renderer.ts|46|34 KB|58|C|12|Skips tiles that fall outside the view|tiles.ts camera.ts layers.ts style.ts
src/map/tiles.ts|34|13 KB|41|C|12|Reads a tile from disk before asking the network|pack.ts cache.ts
src/map/camera.ts|9|21 KB|17|X|2100|Keeps the point under the pointer still while zooming|
src/map/layers.ts|14|23 KB|22|C|900|Draws trails above contour lines|trail.ts style.ts
src/map/style.ts|4|9.5 KB|12|Y|7200|Darkened the path colour for sunlight|theme.json
src/map/labels.ts|7|3.7 KB|15|X|2900|Stops place names from overlapping|layers.ts
src/map/hit.ts|3|12 KB|6|C|8600|Widened the touch area around markers|camera.ts
src/map/contours.ts|5|10 KB|8|C|11500|Simplifies lines at low zoom|layers.ts
src/sync/engine.ts|52|17 KB|67|C|45|Retries only the changes that failed|queue.ts merge.ts client.ts store.ts|2 Type mismatch in retry()
src/sync/queue.ts|18|10 KB|29|C|45|Writes each change to disk before sending it|store.ts
src/sync/merge.ts|27|5.6 KB|33|X|260|Keeps both edits when two devices move a marker|trail.ts clock.ts
src/sync/clock.ts|4|3.5 KB|7|X|9000|Uses the server time only to break ties|
src/sync/client.ts|8|16 KB|16|C|1300|Backs off after three failed attempts|routes.ts
src/sync/status.ts|3|5 KB|9|Y|4200|Shows the last successful sync time|
src/storage/store.ts|29|15 KB|37|C|180|Opens the database in a single transaction|schema.ts migrate.ts
src/storage/schema.ts|11|4.4 KB|19|C|2400|Added an index on trail and date|
src/storage/migrate.ts|8|9.1 KB|13|X|2400|Rolls back when a step fails|schema.ts
src/storage/pack.ts|16|4.2 KB|21|C|700|Checks the pack signature before opening it|checksum.ts
src/storage/cache.ts|9|6.1 KB|18|X|700|Drops the oldest tiles first|limits.json
src/storage/checksum.ts|2|2.6 KB|3|X|15800|Reads large files in chunks|
src/trails/trail.ts|21|26 KB|28|C|1100|Stores the elevation with every point|gpx.ts
src/trails/gpx.ts|12|4 KB|17|X|3100|Accepts files without a time field|
src/trails/record.ts|17|14 KB|24|C|320|Pauses when you stop moving|gps.ts trail.ts queue.ts
src/trails/gps.ts|6|4.3 KB|14|C|320|Ignores jumps larger than fifty metres|
src/trails/elevation.ts|7|10 KB|10|X|6100|Smooths the profile over ten points|trail.ts
src/trails/route.ts|10|12 KB|16|C|5200|Follows paths instead of straight lines|elevation.ts
src/trails/share.ts|3|4.3 KB|5|Y|12800|Removes the start point before sharing|gpx.ts
src/ui/Shell.tsx|13|9.9 KB|31|Y|1500|Moved the search field above the map|MapView.tsx SidePanel.tsx
src/ui/MapView.tsx|16|4.8 KB|34|C|180|Waits for the renderer before drawing|renderer.ts camera.ts
src/ui/SidePanel.tsx|8|4.7 KB|22|Y|1500|Reduced the panel to one column|TrailCard.tsx
src/ui/TrailCard.tsx|5|3.3 KB|17|Y|3600|Shows distance and climb only|trail.ts
src/ui/Search.tsx|6|2.8 KB|13|X|2700|Finds trails by nearby place|store.ts
src/ui/Recorder.tsx|7|8 KB|15|C|320|Added a large stop button|record.ts
src/ui/Downloads.tsx|6|7.7 KB|12|C|700|Shows the space each area needs|pack.ts|1 Missing prop areaSize
src/ui/theme.json|2|714 B|9|Y|7200|Raised the contrast of secondary text|
server/routes.ts|14|4.7 KB|23|X|1300|Split uploads from downloads|auth.ts trails.ts packs.ts
server/auth.ts|9|9.7 KB|14|X|5400|Expires device keys after ninety days|
server/trails.ts|8|10 KB|15|X|1300|Returns only the changes since the last sync|db.ts
server/packs.ts|11|4.1 KB|13|C|2000|Builds one pack for each map square|db.ts
server/db.ts|5|19 KB|8|X|9800|Reuses connections between requests|
server/limits.json|1|1.7 KB|6|Y|5800|Set the pack limit to 200 MB|
docs/architecture.md|22|2.9 KB|19|C|1100|Explains how tiles reach the screen|renderer.ts engine.ts store.ts pack.ts
docs/sync.md|15|11 KB|16|C|260|Describes what happens when two edits meet|merge.ts queue.ts
docs/offline.md|10|4 KB|9|Y|4400|Lists what works without a connection|pack.ts cache.ts
docs/testing.md|5|2.7 KB|7|X|6900|Added the slow network checks|
docs/privacy.md|6|7 KB|5|Y|13000|States that recordings stay on the device|share.ts
docs/design/palette.md|3|8.6 KB|6|Y|7200|Chose colours that read in sunlight|style.ts theme.json
docs/design/map-symbols.md|4|4.5 KB|8|Y|16000|Reduced the marker set to twelve|labels.ts
docs/design/field-notes.md|5|2.4 KB|4|Y|18700|Notes from testing with gloves on|Recorder.tsx
tests/sync.test.ts|13|3.4 KB|31|C|45|Covers a failure halfway through a batch|engine.ts queue.ts|2 Batch test fails after a retry
tests/merge.test.ts|10|11 KB|22|X|260|Added the moved marker case|merge.ts
tests/tiles.test.ts|7|10 KB|18|C|12|Checks that hidden tiles are never read|tiles.ts renderer.ts
tests/store.test.ts|6|14 KB|12|C|2400|Runs every migration from version one|store.ts migrate.ts
tests/gpx.test.ts|4|11 KB|9|X|3100|Covers files without time|gpx.ts
tests/record.test.ts|4|7.9 KB|8|C|320|Replays a walk with two stops|record.ts
tests/fixtures/ridge.gpx|1|226 KB|2|X|20000|Trimmed to four hundred points|gpx.test.ts
tests/fixtures/valley.gpx|1|69 KB|1|X|20000|Added as a flat trail example|gpx.test.ts
tests/fixtures/slow-network.json|1|1.4 KB|3|C|6900|Added a ten second delay|sync.test.ts
scripts/build.ts|6|19 KB|12|X|1500|Leaves test files out of the bundle|config.ts
scripts/release.ts|3|17 KB|7|X|1500|Checks the changelog before a release|CHANGELOG.md
scripts/make-pack.ts|5|10 KB|9|C|2000|Builds a pack from one map square|packs.ts checksum.ts
!Decision|100|23|Y|45|The map works fully offline|Extended to searching saved areas|engine.ts pack.ts tiles.ts offline.md store.ts cache.ts architecture.md|7
!Decision|74|17|C|260|Never lose an edit|Now also covers moved markers|merge.ts queue.ts sync.test.ts sync.md merge.test.ts engine.ts
!Decision|56|12|Y|12|Draw what shows|Applied to contour lines as well|renderer.ts tiles.ts layers.ts tiles.test.ts contours.ts
!Decision|38|8|Y|13000|Recordings stay private|Confirmed for shared trails|share.ts privacy.md record.ts
!Decision|30|9|C|2000|One pack per square|Replaced packs drawn by hand|packs.ts pack.ts make-pack.ts Downloads.tsx
!Decision|16|6|X|5400|Keys, not passwords|Set the ninety day expiry|auth.ts client.ts
!Decision|14|5|Y|3600|Distance and climb come first|Removed average speed from the card|TrailCard.tsx SidePanel.tsx
!Fact|24|7|C|900|Trees block the signal|Measured on three trails|gps.ts client.ts record.ts
!Fact|12|4|X|9000|Phone clocks drift|Measured a gap of four minutes|clock.ts merge.ts
!Fact|9|3|C|2400|Two writers lock it|Confirmed with a small test|store.ts migrate.ts
!Fact|7|3|Y|18700|Gloves need buttons of 56 pixels|Tested in the cold|Recorder.tsx hit.ts field-notes.md
!Fact|6|2|X|3100|Some watches export no time|Seen in two export formats|gpx.ts gpx.test.ts
!Task|20|6|Y|45|Resume downloads|Moved ahead of the 1.0 release|Downloads.tsx pack.ts cache.ts
!Task|13|4|C|320|Save battery|First measurements are done|gps.ts record.ts
!Task|6|2|Y|6100|Show the climb ahead|Waiting for the smoother profile|elevation.ts route.ts
!Task|4|1|X|1300|Remove the old upload route|Planned after version 0.9|routes.ts
~|15|9|C|12|Why the map stutters|Found that hidden tiles were still drawn|renderer.ts tiles.ts tiles.test.ts d2
~|19|14|C|45|Sync fails in tunnels|Fixed by retrying single changes|engine.ts queue.ts sync.test.ts slow-network.json
~|11|7|X|260|Two phones, one marker|Agreed to keep both edits|merge.ts merge.test.ts sync.md
~|8|5|C|320|Recorder stops too early|Added a pause instead of a stop|record.ts gps.ts Recorder.tsx
~|9|6|C|2000|Smaller downloads|Settled on square packs|packs.ts pack.ts make-pack.ts limits.json
~|5|4|X|1500|Prepare version 0.9|Changelog and build are ready|package.json release.ts CHANGELOG.md build.ts
~|4|3|Y|7200|Colours for sunlight|Picked the darker path colour|style.ts palette.md theme.json
~|6|4|X|5400|Sign in without passwords|Moved to one key for each device|auth.ts routes.ts
~|4|3|C|2400|Database upgrade plan|Every step can now be undone|migrate.ts schema.ts store.test.ts
~|3|2|X|3100|Import from a watch|Works without time now|gpx.ts ridge.gpx
~|3|2|Y|1500|Simplify the side panel|Down to one column|SidePanel.tsx Shell.tsx`},

{ id: 'quietfeed', kind: 'repo', name: 'quietfeed', cut: -4, spent: 20000, saved: -1200, savedBy: [0, 0, 300, -1500], root: 'Work/quietfeed', connected: {}, failing: [], sizes: {'': '310 KB'}, used: {minutes: 300, by: 'claude'}, raw: `
README.md|8|4.3 KB|3|Y|17300|Described the first goal|
CLAUDE.md|6|6 KB|3|Y|17600|Keep the page free of libraries|
index.html|13|4.1 KB|6|C|17300|Shows one article at a time|reader.js style.css
reader.js|27|11 KB|12|C|17300|Remembers where you stopped|feeds.json|1 Saved position is undefined
style.css|7|2.7 KB|8|Y|17600|Set a comfortable line length|
feeds.json|3|2.7 KB|4|Y|18000|Added two sources|
!Decision|46|4|Y|17300|One article at a time|Replaced the long list|index.html reader.js README.md
!Task|9|1|Y|17600|Read without a connection|Not started|reader.js
~|11|4|C|17300|Start the reader|Built the first page|index.html reader.js style.css`},

{ id: 'odd', kind: 'folder', name: 'Odd <b>names</b> & `ticks`', root: 'Desk/<odd>', raw: [
  'src/a%7Cb.rs|4|2 KB|3|C|5|Uses <script>alert(1)</script> as text|src/two%20words.md',
  'src/two%20words.md|6|1 KB|1|X|9|Said `hello` and ${no}|',
  '%21important.md|2|400 B|0||60||src/mod.rs',
  '%7Elock.txt|1|10 B|0||60||',
  'line%0Abreak.txt|1|10 B|1|Y|60||',
  'constructor/__proto__|3|1 KB|1|C|70|A folder with a reserved name|',
  'src/mod.rs|3|1 KB|2|C|70||', 'lib/mod.rs|3|1 KB|2|C|70||src/mod.rs',
  '!finding|5|1|C|5|Two <i>titles</i> alike|First|lib/mod.rs|11', '!finding|4|1|C|5|Two <i>titles</i> alike|Second|src/mod.rs|12'].join('\n') },

{ id: 'one', kind: 'folder', name: 'One page', root: 'Desk/One page', raw: 'notes.md|1|300 B|1|Y|1|Started|' },

{ id: 'empty', kind: 'folder', name: 'Nothing yet', root: 'Desk/Nothing yet', raw: '' }
];
