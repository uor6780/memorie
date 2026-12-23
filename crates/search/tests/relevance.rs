//! A small shop project and what a developer would expect to be handed for each prompt.
//! The prompts were written before any ranking weight was tuned.

use store::{FileRow, NewError, NewNote, Store};

const FILES: &[(&str, &str, &str)] = &[
    ("src/payments/charge.ts", "createCharge", "import { stripe } from './client';\n\nexport async function createCharge(order: Order) {\n  const amount = toCents(order.total);\n  return stripe.charges.create({ amount, currency: order.currency });\n}"),
    ("src/payments/refund.ts", "refundOrder", "export async function refundOrder(orderId: string, reason: string) {\n  const charge = await findCharge(orderId);\n  if (charge.refunded) throw new Error('already refunded');\n  return stripe.refunds.create({ charge: charge.id, reason });\n}"),
    ("src/payments/webhook.ts", "handleWebhook", "export async function handleWebhook(req: Request) {\n  const signature = req.headers.get('stripe-signature');\n  const event = stripe.webhooks.constructEvent(await req.text(), signature, secret);\n  if (event.type === 'charge.succeeded') await markPaid(event.data);\n}"),
    ("src/auth/session.ts", "refreshSession", "export function refreshSession(token: string) {\n  const session = decode(token);\n  if (session.expiresAt < Date.now()) return null;\n  return issue(session.userId, SESSION_TTL);\n}"),
    ("src/auth/login.ts", "login", "export async function login(email: string, password: string) {\n  const user = await users.findByEmail(email);\n  if (!user || !(await verify(user.hash, password))) throw new AuthError('bad credentials');\n  return refreshSession(issue(user.id));\n}"),
    ("src/auth/password-reset.ts", "requestReset", "export async function requestReset(email: string) {\n  const token = randomToken();\n  await resets.save(email, token, HOUR);\n  await sendMail(email, 'reset-password', { token });\n}"),
    ("src/auth/permissions.ts", "can", "export function can(user: User, action: Action) {\n  return ROLES[user.role].includes(action);\n}\nconst ROLES = { admin: ['read', 'write', 'delete'], viewer: ['read'] };"),
    ("src/ui/Button.tsx", "Button", "export function Button({ kind = 'primary', disabled, children, ...rest }: Props) {\n  return <button className={styles[kind]} disabled={disabled} {...rest}>{children}</button>;\n}"),
    ("src/ui/Modal.tsx", "Modal", "export function Modal({ open, onClose, children }: Props) {\n  useEffect(() => trapFocus(ref.current), [open]);\n  if (!open) return null;\n  return <dialog ref={ref} onCancel={onClose}>{children}</dialog>;\n}"),
    ("src/ui/DatePicker.tsx", "DatePicker", "export function DatePicker({ value, onChange }: Props) {\n  const [month, setMonth] = useState(startOfMonth(value));\n  return <Calendar month={month} selected={value} onSelect={onChange} />;\n}"),
    ("src/ui/Table.tsx", "Table", "export function Table({ rows, columns }: Props) {\n  return <table>{rows.map((row) => <Row key={row.id} row={row} columns={columns} />)}</table>;\n}"),
    ("src/ui/theme.css", "theme", ":root {\n  --background: #ffffff;\n  --text: #1b1b1b;\n}\n[data-theme='dark'] {\n  --background: #161616;\n  --text: #f2f2f2;\n}"),
    ("src/utils/format-date.ts", "formatDate", "export function formatDate(date: Date, locale = 'en') {\n  return new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeZone: 'UTC' }).format(date);\n}"),
    ("src/utils/currency.ts", "toCents", "export function toCents(value: number) {\n  return Math.round(value * 100);\n}\nexport function formatPrice(cents: number, currency: string) {\n  return new Intl.NumberFormat('en', { style: 'currency', currency }).format(cents / 100);\n}"),
    ("src/utils/logger.ts", "logger", "export const logger = {\n  info: (message: string) => write('info', message),\n  warn: (message: string) => write('warn', message),\n};"),
    ("src/cart/cart.ts", "addItem", "export function addItem(cart: Cart, item: Item, quantity = 1) {\n  const line = cart.lines.find((l) => l.sku === item.sku);\n  if (line) line.quantity += quantity;\n  else cart.lines.push({ sku: item.sku, price: item.price, quantity });\n}"),
    ("src/cart/discount.ts", "applyCoupon", "export function applyCoupon(cart: Cart, coupon: Coupon) {\n  if (coupon.expiresAt < new Date()) throw new CouponError('expired');\n  return cart.total * (1 - coupon.percent / 100);\n}"),
    ("src/orders/orders.ts", "listOrders", "export async function listOrders(userId: string, page: number) {\n  return db.query('SELECT * FROM orders WHERE user_id = $1 LIMIT 20 OFFSET $2', [userId, page * 20]);\n}"),
    ("src/orders/invoice.ts", "renderInvoice", "export function renderInvoice(order: Order) {\n  const pdf = new PdfDocument();\n  pdf.text(`Invoice ${order.number}`);\n  order.lines.forEach((line) => pdf.row(line.name, line.price));\n  return pdf.end();\n}"),
    ("src/search/product-search.ts", "searchProducts", "export async function searchProducts(query: string, filters: Filters) {\n  const results = await engine.search(query, { filter: toFilter(filters), limit: 24 });\n  return results.hits;\n}"),
    ("src/mail/send.ts", "sendMail", "export async function sendMail(to: string, template: string, data: object) {\n  const html = render(template, data);\n  await transport.send({ to, html, subject: subjects[template] });\n}"),
    ("src/db/migrate.ts", "migrate", "export async function migrate(db: Database) {\n  for (const migration of await pending(db)) {\n    await db.transaction(() => migration.up(db));\n  }\n}"),
    ("src/db/pool.ts", "pool", "export const pool = new Pool({\n  connectionString: env.DATABASE_URL,\n  max: 10,\n  idleTimeoutMillis: 30_000,\n});"),
    ("src/api/router.ts", "router", "router.get('/orders', requireUser, listOrdersHandler);\nrouter.post('/orders', requireUser, createOrderHandler);\nrouter.post('/webhooks/stripe', handleWebhook);"),
    ("src/api/rate-limit.ts", "rateLimit", "export function rateLimit(max: number, windowMs: number) {\n  return async (req, next) => {\n    if ((await hits.increment(req.ip, windowMs)) > max) return new Response(null, { status: 429 });\n    return next();\n  };\n}"),
    ("src/uploads/images.ts", "resizeImage", "export async function resizeImage(file: File, width: number) {\n  const image = await decodeImage(file);\n  return image.resize({ width }).toFormat('webp');\n}"),
    ("src/i18n/translations.ts", "translate", "export function translate(key: string, language: Language) {\n  return messages[language][key] ?? messages.en[key];\n}"),
    ("src/jobs/cleanup.ts", "cleanup", "export async function cleanup() {\n  await db.query('DELETE FROM carts WHERE updated_at < now() - interval 30 day');\n}\nschedule('0 3 * * *', cleanup);"),
    ("tests/charge.test.ts", "createCharge", "describe('createCharge', () => {\n  it('sends the amount in cents', async () => {\n    await createCharge({ total: 12.5, currency: 'eur' });\n    expect(stripe.charges.create).toHaveBeenCalledWith({ amount: 1250, currency: 'eur' });\n  });\n});"),
    ("tests/session.test.ts", "refreshSession", "describe('refreshSession', () => {\n  it('returns null for an expired session', () => {\n    expect(refreshSession(expiredToken)).toBeNull();\n  });\n});"),
    ("docs/deploy.md", "Deployment", "# Deployment\n\nPush to main. The pipeline builds the image and releases it to staging.\nTo roll back, run `make rollback VERSION=<previous>`."),
    ("docs/plan.md", "Roadmap", "# Roadmap\n\nFirst quarter: saved carts and gift cards.\nSecond quarter: a mobile app and subscriptions."),
    ("package.json", "package.json", "{\n  \"name\": \"shop\",\n  \"scripts\": { \"build\": \"vite build\", \"test\": \"vitest\" },\n  \"dependencies\": { \"stripe\": \"^14.0.0\" }\n}"),
    ("README.md", "Shop", "# Shop\n\nOnline shop with a cart, orders and card payments.\n\n## Install\n\nRun `npm install` and then `npm run dev`."),
];

/// Prompt and the acceptable first answers: a path, `note:<n>` or `error:<n>` (1-based).
const PROMPTS: &[(&str, &[&str])] = &[
    ("el cobro falla cuando el pedido tiene decimales", &["src/payments/charge.ts", "note:1", "error:1"]),
    ("arregla la fecha, sale un día antes en la factura", &["src/utils/format-date.ts", "src/orders/invoice.ts", "note:2"]),
    ("la sesión caduca demasiado pronto", &["src/auth/session.ts"]),
    ("cambia el color del botón principal", &["src/ui/Button.tsx"]),
    ("quiero devolver el dinero de un pedido", &["src/payments/refund.ts"]),
    ("el usuario no puede restablecer la contraseña", &["src/auth/password-reset.ts"]),
    ("añade un cupón de descuento al carrito", &["src/cart/discount.ts"]),
    ("el modo oscuro no cambia el fondo", &["src/ui/theme.css"]),
    ("la ventana modal no se cierra", &["src/ui/Modal.tsx"]),
    ("mejora la búsqueda de productos", &["src/search/product-search.ts"]),
    ("no llegan los correos", &["src/mail/send.ts"]),
    ("las imágenes subidas pesan mucho", &["src/uploads/images.ts"]),
    ("falla la migración de la base de datos", &["src/db/migrate.ts"]),
    ("traduce los mensajes a otro idioma", &["src/i18n/translations.ts"]),
    ("cómo se hace el despliegue?", &["docs/deploy.md"]),
    ("los permisos del administrador no funcionan", &["src/auth/permissions.ts"]),
    ("limita el número de peticiones por IP", &["src/api/rate-limit.ts"]),
    ("the amount charged by Stripe is wrong for some orders", &["src/payments/charge.ts", "note:1", "error:1"]),
    ("dates show the wrong day in invoices", &["src/utils/format-date.ts", "src/orders/invoice.ts", "note:2"]),
    ("users get logged out, look at the session refresh", &["src/auth/session.ts"]),
    ("webhook signature verification fails", &["src/payments/webhook.ts", "note:3"]),
    ("add a loading state to the primary button", &["src/ui/Button.tsx"]),
    ("calendar opens on the wrong month", &["src/ui/DatePicker.tsx"]),
    ("add pagination to the orders list", &["src/orders/orders.ts"]),
    ("increase the database connection pool", &["src/db/pool.ts"]),
    ("how do we roll back a release?", &["docs/deploy.md"]),
    ("resize uploaded images to webp", &["src/uploads/images.ts"]),
    ("old carts are never deleted by the nightly job", &["src/jobs/cleanup.ts"]),
    ("format prices with the right currency symbol", &["src/utils/currency.ts"]),
    ("run the session tests and fix the expired case", &["tests/session.test.ts", "src/auth/session.ts"]),
    ("increase item quantity when the same sku is added to the cart", &["src/cart/cart.ts"]),
    ("sort the table rows by column", &["src/ui/Table.tsx"]),
];

/// Written after the weights were set, to see how they do on wording nobody tuned for.
const HELD_OUT: &[(&str, &[&str])] = &[
    ("el reembolso da error si ya se hizo", &["src/payments/refund.ts"]),
    ("no puedo iniciar sesión con mi email", &["src/auth/login.ts", "src/auth/session.ts"]),
    ("genera la factura en pdf con el logo", &["src/orders/invoice.ts"]),
    ("el calendario empieza en domingo", &["src/ui/DatePicker.tsx"]),
    ("los precios salen con céntimos de más", &["src/utils/currency.ts"]),
    ("quiero ordenar las columnas de la tabla", &["src/ui/Table.tsx"]),
    ("agotamos las conexiones a la base de datos", &["src/db/pool.ts"]),
    ("añade una ruta nueva a la api", &["src/api/router.ts"]),
    ("customers cannot reset their password", &["src/auth/password-reset.ts"]),
    ("expired coupons are still accepted", &["src/cart/discount.ts"]),
    ("focus escapes from the dialog", &["src/ui/Modal.tsx"]),
    ("the viewer role should not be able to delete", &["src/auth/permissions.ts"]),
    ("add French to the translations", &["src/i18n/translations.ts"]),
    ("we return 429 too early", &["src/api/rate-limit.ts"]),
    ("emails go out with an empty subject", &["src/mail/send.ts"]),
    ("filter products by brand", &["src/search/product-search.ts"]),
];

const SILENT: &[&str] = &[
    "hola", "hello there!", "gracias, perfecto", "thanks, looks good", "sí, hazlo", "ok, continue",
    "vale, sigue", "yes please", "arréglalo", "fix it", "what do you think?", "¿qué opinas?",
    "try again", "ahora lo otro", "tell me a joke about penguins", "buenos días, ¿cómo estás?",
    "commit and push", "write a poem about the sea", "1", "", "???",
];

fn shop() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_at(&dir.path().join("memory/memory.db"), dir.path()).unwrap();
    for (path, title, body) in FILES {
        store
            .upsert_file(&FileRow {
                path: path.to_string(),
                hash: "1".into(),
                size: body.len() as i64,
                tokens: body.len() as i64 / 4,
                ..Default::default()
            })
            .unwrap();
        store.index_chunk("file", path, Some(path), title, Some(1), body).unwrap();
    }
    for (kind, text, why, path) in [
        ("failed_attempt", "Multiplying the charge total by 100 without rounding", "Stripe rejects amounts with decimals", "src/payments/charge.ts"),
        ("decision", "Dates are formatted in UTC everywhere", "Invoices showed the previous day in some time zones", "src/utils/format-date.ts"),
        ("finding", "The webhook needs the raw request body to verify the signature", "Parsing the JSON first changes the bytes", "src/payments/webhook.ts"),
    ] {
        store
            .add_note(&NewNote {
                kind: kind.into(),
                text: text.into(),
                why: Some(why.into()),
                author: "claude".into(),
                files: vec![path.into()],
                ..Default::default()
            })
            .unwrap();
    }
    store
        .record_error(&NewError {
            fingerprint: "a".into(),
            message: "Invalid integer: 1250.0000001 in charge amount".into(),
            path: Some("src/payments/charge.ts".into()),
            line: Some(5),
            command: "npm test".into(),
        })
        .unwrap();
    (dir, store)
}

/// Hits in first place, hits in the first three, and prompts that got a packet, in percent.
fn measure(name: &str, prompts: &[(&str, &[&str])]) -> [usize; 3] {
    let (_dir, store) = shop();
    let mut counts = [0; 3];
    for (index, (prompt, expected)) in prompts.iter().enumerate() {
        let names: Vec<String> = search::search(&store, prompt, 3)
            .unwrap()
            .into_iter()
            .map(|hit| match hit.kind.as_str() {
                "file" => hit.reference,
                kind => format!("{kind}:{}", hit.reference),
            })
            .collect();
        let rank = names.iter().position(|name| expected.contains(&name.as_str()));
        let delivered = search::packet(&store, &format!("s{index}"), prompt, 3000).unwrap().is_some();
        for (count, hit) in counts.iter_mut().zip([rank == Some(0), rank.is_some(), delivered]) {
            *count += usize::from(hit);
        }
        if rank != Some(0) || !delivered {
            println!("{prompt:?}: {names:?}, delivered: {delivered}");
        }
    }
    println!("{name}: top-1, top-3, delivered {counts:?} of {}", prompts.len());
    counts.map(|count| count * 100 / prompts.len())
}

#[test]
fn finds_what_the_prompt_is_about() {
    for (name, prompts) in [("main", PROMPTS), ("held out", HELD_OUT)] {
        let [first, third, delivered] = measure(name, prompts);
        assert!(first >= 80 && third >= 90 && delivered >= 70);
    }
}

#[test]
fn stays_silent_without_a_clear_match() {
    let (_dir, store) = shop();
    for prompt in SILENT {
        let packet = search::packet(&store, "s", prompt, 3000).unwrap();
        assert!(packet.is_none(), "{prompt:?} got {packet:?}");
    }
}
