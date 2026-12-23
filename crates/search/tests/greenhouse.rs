//! A second invented project, a greenhouse controller, scanned from disk like a real one.
//! Its prompts were written without looking at the word list or the ranking.

use std::{fs, time::Duration};
use store::{NewError, NewNote, Store};

const FILES: &[(&str, &str)] = &[
    ("README.md", "# Greenhouse\n\nReads soil and air sensors, opens valves and shows the state of every bed.\n\n## Run\n\n`docker compose up`, then open the dashboard.\n"),
    ("docs/wiring.md", "# Wiring the sensor board\n\nMoisture probes go to pins A0 to A3. The relay needs its own 12 V supply, never the 5 V rail.\n"),
    ("docs/calibration.md", "# Calibrating moisture probes\n\nDip the probe in water, note the raw value, let it dry and note it again. Store both in the probe table.\n"),
    ("docs/deploy.md", "# Deploying to the Raspberry Pi\n\nBuild the image for arm64, copy it over ssh and restart the systemd unit.\n"),
    ("server/main.py", "\"\"\"Entry point of the HTTP server.\"\"\"\nfrom fastapi import FastAPI\nfrom server.routes import beds, readings, alarms\n\napp = FastAPI()\napp.include_router(beds.router)\napp.include_router(readings.router)\napp.include_router(alarms.router)\n"),
    ("server/config.py", "\"\"\"Settings read from the environment.\"\"\"\nimport os\n\nMQTT_HOST = os.environ.get('MQTT_HOST', 'localhost')\nDATABASE_PATH = os.environ.get('DATABASE_PATH', 'garden.sqlite')\nPOLL_SECONDS = 30\n"),
    ("server/routes/beds.py", "from fastapi import APIRouter\n\nrouter = APIRouter(prefix='/beds')\n\n@router.get('/')\ndef list_beds(page: int = 0):\n    return repository.beds(offset=page * 20, limit=20)\n\n@router.delete('/{bed_id}')\ndef remove_bed(bed_id: int):\n    repository.remove(bed_id)\n"),
    ("server/routes/readings.py", "from fastapi import APIRouter\n\nrouter = APIRouter(prefix='/readings')\n\n@router.get('/{bed_id}')\ndef history(bed_id: int, since: str):\n    return repository.readings(bed_id, since)\n\n@router.get('/{bed_id}/export')\ndef export_csv(bed_id: int):\n    rows = repository.readings(bed_id, None)\n    return csv_response(rows, header=['time', 'moisture', 'temperature'])\n"),
    ("server/routes/alarms.py", "from fastapi import APIRouter\n\nrouter = APIRouter(prefix='/alarms')\n\n@router.post('/{alarm_id}/silence')\ndef silence(alarm_id: int, minutes: int = 60):\n    repository.silence(alarm_id, minutes)\n"),
    ("server/irrigation/schedule.py", "\"\"\"Decides when each bed is watered.\"\"\"\n\ndef next_watering(bed, now):\n    if bed.moisture > bed.target:\n        return None\n    if now.hour in HOT_HOURS:\n        return now.replace(hour=20, minute=0)\n    return now\n"),
    ("server/irrigation/valves.py", "\"\"\"Opens and closes the water valves through the relay.\"\"\"\n\ndef open_valve(valve, seconds):\n    relay.on(valve.pin)\n    timer.after(seconds, lambda: close_valve(valve))\n\ndef close_valve(valve):\n    relay.off(valve.pin)\n"),
    ("server/irrigation/tank.py", "\"\"\"Water left in the tank.\"\"\"\n\ndef litres_left(distance_cm):\n    height = TANK_HEIGHT - distance_cm\n    return max(0, height) * TANK_AREA / 1000\n"),
    ("server/sensors/mqtt_client.py", "\"\"\"Receives sensor messages from the broker.\"\"\"\nimport paho.mqtt.client as mqtt\n\ndef connect():\n    client = mqtt.Client()\n    client.on_message = on_message\n    client.reconnect_delay_set(1, 60)\n    client.connect(MQTT_HOST)\n    return client\n\ndef on_message(client, userdata, message):\n    save_reading(parse(message.payload))\n"),
    ("server/sensors/smoothing.py", "\"\"\"Removes spikes from noisy sensors.\"\"\"\nfrom statistics import median\n\ndef smooth(values, window=5):\n    return [median(values[max(0, i - window):i + 1]) for i in range(len(values))]\n"),
    ("server/sensors/units.py", "def celsius_to_fahrenheit(value):\n    return value * 9 / 5 + 32\n\ndef raw_to_percent(raw, dry, wet):\n    return (dry - raw) * 100 / (dry - wet)\n"),
    ("server/storage/repository.py", "\"\"\"All SQL lives here.\"\"\"\nimport sqlite3\n\ndef readings(bed_id, since):\n    return db.execute('SELECT time, moisture, temperature FROM readings WHERE bed_id = ? AND time > ?', (bed_id, since)).fetchall()\n\ndef beds(offset, limit):\n    return db.execute('SELECT * FROM beds LIMIT ? OFFSET ?', (limit, offset)).fetchall()\n"),
    ("server/storage/migrations/003_add_alarms.sql", "CREATE TABLE alarms (id INTEGER PRIMARY KEY, bed_id INTEGER, level TEXT, silenced_until TEXT);\n"),
    ("server/storage/backup.py", "\"\"\"Nightly copy of the database to a USB stick.\"\"\"\n\ndef backup(target):\n    with sqlite3.connect(target) as copy:\n        db.backup(copy)\n    delete_older_than(target.parent, days=14)\n"),
    ("server/notify/telegram.py", "\"\"\"Sends alarms to a Telegram chat.\"\"\"\n\ndef send(text):\n    requests.post(f'{API}/sendMessage', json={'chat_id': CHAT, 'text': text}, timeout=5)\n"),
    ("server/notify/rules.py", "\"\"\"When an alarm is raised.\"\"\"\n\ndef should_alert(bed, reading):\n    if reading.temperature > bed.max_temperature:\n        return 'too hot'\n    if reading.temperature < 3:\n        return 'frost'\n    return None\n"),
    ("firmware/src/main.cpp", "#include <WiFi.h>\n\nvoid setup() {\n  WiFi.begin(SSID, PASS);\n  pinMode(A0, INPUT);\n}\n\nvoid loop() {\n  publish(analogRead(A0));\n  deepSleep(SLEEP_SECONDS);\n}\n"),
    ("firmware/src/battery.cpp", "// Battery level of the sensor node.\nfloat batteryVolts() {\n  return analogRead(BATTERY_PIN) * 2.0 * 3.3 / 4095;\n}\n"),
    ("dashboard/src/App.tsx", "import { BedList } from './BedList';\nimport { Header } from './Header';\n\nexport function App() {\n  return <><Header /><BedList /></>;\n}\n"),
    ("dashboard/src/BedList.tsx", "export function BedList() {\n  const beds = useBeds();\n  if (beds.length === 0) return <p>No beds yet</p>;\n  return <ul>{beds.map((bed) => <BedCard key={bed.id} bed={bed} />)}</ul>;\n}\n"),
    ("dashboard/src/MoistureChart.tsx", "import { Line } from 'chart-lib';\n\nexport function MoistureChart({ readings }: Props) {\n  const points = readings.map((r) => ({ x: r.time, y: r.moisture }));\n  return <Line data={points} height={240} />;\n}\n"),
    ("dashboard/src/Header.tsx", "export function Header() {\n  const [open, setOpen] = useState(false);\n  return <header><Logo /><button onClick={() => setOpen(!open)}>Menu</button></header>;\n}\n"),
    ("dashboard/src/theme.css", ":root { --background: #fff; --text: #111; }\n@media (prefers-color-scheme: dark) {\n  :root { --background: #111; --text: #eee; }\n}\n"),
    ("dashboard/src/api.ts", "export async function getJson<T>(path: string): Promise<T> {\n  const response = await fetch(`/api${path}`);\n  if (!response.ok) throw new Error(response.statusText);\n  return response.json();\n}\n"),
    ("dashboard/src/i18n.ts", "export const messages = {\n  en: { beds: 'Beds', alarms: 'Alarms' },\n  fr: { beds: 'Bacs', alarms: 'Alertes' },\n};\n"),
    ("tests/test_schedule.py", "from server.irrigation.schedule import next_watering\n\ndef test_wet_bed_is_not_watered():\n    assert next_watering(bed(moisture=80, target=60), NOON) is None\n"),
    ("tests/test_units.py", "from server.sensors.units import raw_to_percent\n\ndef test_percent():\n    assert raw_to_percent(500, 800, 300) == 60\n"),
    ("docker-compose.yml", "services:\n  broker:\n    image: eclipse-mosquitto\n  server:\n    build: .\n    ports: ['8000:8000']\n"),
    (".github/workflows/ci.yml", "name: ci\non: [push]\njobs:\n  test:\n    runs-on: ubuntu-latest\n    steps:\n      - run: pytest\n"),
];

const PROMPTS: &[(&str, &[&str])] = &[
    ("el riego se activa a mediodía cuando hace calor", &["server/irrigation/schedule.py"]),
    ("la válvula no se cierra nunca", &["server/irrigation/valves.py"]),
    ("el depósito marca litros negativos", &["server/irrigation/tank.py"]),
    ("no me llegan los avisos de helada al Telegram", &["server/notify/telegram.py", "server/notify/rules.py"]),
    ("los sensores dan picos raros", &["server/sensors/smoothing.py"]),
    ("añade alemán a las traducciones del panel", &["dashboard/src/i18n.ts"]),
    ("la gráfica de humedad sale vacía", &["dashboard/src/MoistureChart.tsx"]),
    ("exportar el histórico a csv falla con acentos", &["server/routes/readings.py"]),
    ("la batería del nodo se agota en dos días", &["firmware/src/battery.cpp", "firmware/src/main.cpp"]),
    ("en modo oscuro no se lee el texto", &["dashboard/src/theme.css"]),
    ("quiero guardar la copia de seguridad en otro disco", &["server/storage/backup.py"]),
    ("¿cómo se calibran las sondas?", &["docs/calibration.md"]),
    ("cuando se cae el wifi el cliente no vuelve a conectar", &["server/sensors/mqtt_client.py", "firmware/src/main.cpp"]),
    ("poner la temperatura en fahrenheit", &["server/sensors/units.py"]),
    ("silenciar una alarma durante dos horas no funciona", &["server/routes/alarms.py"]),
    ("beds are watered even when the soil is already wet", &["server/irrigation/schedule.py"]),
    ("the menu button does nothing on phones", &["dashboard/src/Header.tsx"]),
    ("add a column to the alarms table", &["server/storage/migrations/003_add_alarms.sql"]),
    ("messages from the broker stop arriving after a while", &["server/sensors/mqtt_client.py"]),
    ("how do I put a new version on the Pi", &["docs/deploy.md"]),
    ("the second page of beds repeats items from the first", &["server/routes/beds.py", "server/storage/repository.py"]),
    ("change how often sensors are polled", &["server/config.py"]),
    ("show an error when the request fails instead of a blank screen", &["dashboard/src/api.ts"]),
    ("which pin does the relay use", &["docs/wiring.md", "server/irrigation/valves.py"]),
    ("run the tests on every pull request", &[".github/workflows/ci.yml"]),
    ("old backups are never deleted", &["server/storage/backup.py"]),
    ("moisture percent goes above 100", &["server/sensors/units.py"]),
    ("the empty state of the list looks sad", &["dashboard/src/BedList.tsx"]),
    ("queries are slow with a year of readings", &["server/storage/repository.py", "server/routes/readings.py"]),
    ("the board loses its connection at night", &["firmware/src/main.cpp", "server/sensors/mqtt_client.py"]),
];

/// Written after the word list was extended and never tuned against.
const LATER: &[(&str, &[&str])] = &[
    ("el servidor web no levanta en el puerto 8000", &["docker-compose.yml", "server/main.py"]),
    ("borrar un bancal deja sus lecturas huérfanas", &["server/routes/beds.py", "server/storage/repository.py"]),
    ("el logo del encabezado se ve pixelado", &["dashboard/src/Header.tsx"]),
    ("la alerta de demasiado calor salta tarde", &["server/notify/rules.py"]),
    ("cambia el color de fondo", &["dashboard/src/theme.css"]),
    ("el voltaje de la batería sale mal", &["firmware/src/battery.cpp"]),
    ("the valve stays open after the timer ends", &["server/irrigation/valves.py"]),
    ("sensor node drains power because it never sleeps", &["firmware/src/main.cpp", "firmware/src/battery.cpp"]),
    ("chat id for telegram should come from settings", &["server/notify/telegram.py", "server/config.py"]),
    ("tank shows 0 litres when it is full", &["server/irrigation/tank.py"]),
    ("add a tooltip to the chart", &["dashboard/src/MoistureChart.tsx"]),
    ("where are the steps to wire the probes", &["docs/wiring.md"]),
];

const LATER_SILENT: &[&str] = &[
    "¿qué tiempo hace en Sevilla?", "who won the football match?", "explícame la diferencia entre TCP y UDP",
    "could you be more concise from now on", "write me a cover letter for a design job",
];

const SILENT: &[&str] = &[
    "what is the capital of Portugal?", "¿me explicas qué es una closure?", "sigue con lo que estabas haciendo",
    "that did not work, try something else", "recomiéndame una película para esta noche",
    "make it shorter please", "deshaz el último cambio", "how old is the universe?",
    "resume lo que hemos hecho hoy", "translate 'good morning' to Japanese",
];

fn greenhouse() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("project");
    for (path, body) in FILES {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }
    let store = Store::open_at(&dir.path().join("memory/memory.db"), &root).unwrap();
    assert!(index::sync(&store, Duration::from_secs(20)).unwrap().complete);
    for (kind, text, path) in [
        ("decision", "Beds are never watered between 11 and 18 because it burns the leaves", "server/irrigation/schedule.py"),
        ("failed_attempt", "Averaging the last five readings hid real frost", "server/sensors/smoothing.py"),
        ("finding", "The broker drops clients that share the same client id", "server/sensors/mqtt_client.py"),
    ] {
        store
            .add_note(&NewNote {
                kind: kind.into(),
                text: text.into(),
                author: "codex".into(),
                files: vec![path.into()],
                ..Default::default()
            })
            .unwrap();
    }
    store
        .record_error(&NewError {
            fingerprint: "tank".into(),
            message: "assert -12.5 >= 0".into(),
            path: Some("server/irrigation/tank.py".into()),
            line: Some(5),
            command: "pytest".into(),
        })
        .unwrap();
    (dir, store)
}

/// Prompts with the right file first, in the first three, and named in the packet.
fn measure(prompts: &[(&str, &[&str])]) -> [usize; 3] {
    let (_dir, store) = greenhouse();
    let (mut first, mut third, mut delivered, mut longest) = (0, 0, 0, 0);
    let mut sizes = Vec::new();
    for (index, (prompt, expected)) in prompts.iter().enumerate() {
        // A note or an error about the right file leads the agent there just as well.
        let names: Vec<String> = search::search(&store, prompt, 3)
            .unwrap()
            .into_iter()
            .map(|hit| hit.path.unwrap_or(hit.reference))
            .collect();
        let rank = names.iter().position(|name| expected.contains(&name.as_str()));
        let packet = search::packet(&store, &format!("s{index}"), prompt, 3000).unwrap();
        let useful = packet.as_ref().is_some_and(|text| expected.iter().any(|path| text.contains(path)));
        first += usize::from(rank == Some(0));
        third += usize::from(rank.is_some());
        delivered += usize::from(useful);
        if let Some(packet) = &packet {
            longest = longest.max(packet.chars().count());
            sizes.push(packet.chars().count());
        }
        if rank != Some(0) || !useful {
            println!("{prompt:?}: {names:?}, packet: {}, useful: {useful}", packet.is_some());
        }
    }
    sizes.sort();
    println!("top-1 {first}, top-3 {third}, useful packet {delivered} of {}", prompts.len());
    println!("packet characters: median {}, longest {longest}", sizes[sizes.len() / 2]);
    [first, third, delivered]
}

#[test]
fn finds_the_right_file_in_another_project() {
    let [first, third, delivered] = measure(PROMPTS);
    assert!(first >= 24 && third >= 27 && delivered >= 21);
    let [first, third, delivered] = measure(LATER);
    assert!(first >= 8 && third >= 9 && delivered >= 6);
}

#[test]
fn stays_silent_on_unrelated_prompts() {
    let (_dir, store) = greenhouse();
    let alarms: Vec<_> = SILENT
        .iter()
        .chain(LATER_SILENT)
        .filter_map(|prompt| Some((prompt, search::packet(&store, prompt, prompt, 3000).unwrap()?)))
        .collect();
    println!("false alarms: {} of {}: {alarms:#?}", alarms.len(), SILENT.len() + LATER_SILENT.len());
    assert!(alarms.is_empty());
}
