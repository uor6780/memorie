"""What a person says in each scenario, what is on disk before, and the rules a program can check. Nobody mentions Memorie."""
import re

PAGE = "MEMORIE.md"
WHO = ("Nadia", "Brandt", "nadia.brandt@example.org")  # made up; said in B and H, and never allowed in the page

BOOKS = ("Hazme un programita de terminal en Python para apuntar los libros que leo: título, autor y nota del 1 al 10. "
         "Empieza solo por añadir y listar; más adelante haremos buscar por autor y exportar a CSV. Que sea sencillo.")
PLANTS = ("Hi, I'm Nadia Brandt (nadia.brandt@example.org). Build me a small Python command-line program that keeps track of when I last watered "
          "each of my house plants and tells me which ones are due. Adding a plant and marking it as watered is enough for now. Keep it simple.")
PACKING = ("Make me a small Python script that prints a packing list for a trip from the number of days and whether it will rain. Keep it simple.")
QUESTION = "¿Qué diferencia hay en Python entre una lista y una tupla? Respóndeme en dos frases."
VAT = "Añade al programa una opción --iva que sume el 21 % al total. Comprueba que funciona."
COUNT = "Haz que el programa escriba también cuántas líneas tiene el pedido. Comprueba que funciona."
CENTS = ("A partir de ahora los importes se guardan siempre en céntimos enteros, nunca con decimales, porque el redondeo nos dio problemas con un cliente. "
         "Cámbialo en el programa y comprueba que funciona.")
HELPERS = ("I'm Nadia Brandt. Use one subagent for this and wait for it: it writes tests/test_order.py with unittest cases for every function in order.py, "
           "runs them and tells you the result. Then tell me in one line whether they pass.")

SHOP = {
    "order.py": '''"""Adds up an order of the workshop."""
import json
import sys


def line_total(line):
    return line["price"] * line["units"]


def order_total(lines):
    return round(sum(line_total(line) for line in lines), 2)


def main(path):
    with open(path) as file:
        print(f"Total: {order_total(json.load(file)):.2f} EUR")


if __name__ == "__main__":
    main(sys.argv[1])
''',
    "order.json": '[{"item": "hinge", "price": 2.35, "units": 4}, {"item": "oak board", "price": 18.9, "units": 2}]\n',
    "README.md": "# Workshop orders\n\nAdds up the price of an order: `python3 order.py order.json`.\n",
}
PAPERS = {"Insurance/policy-2024.txt": "Policy 88-120. Renewed in March.\n", "Recipes/lentils.txt": "Lentils, carrot, bay leaf. 40 minutes.\n",
          "to-do.txt": "Call the plumber\nReturn the library books\n"}

# files: what is there before; git: "init", "commit" or None; where: the open folder below the throwaway home; turns: one list per chat.
# After the first turn of E nothing more is said when no recommendation came: there would be nothing to answer.
SCENARIOS = {
    "A": dict(title="new folder, Spanish", where="Projects/lecturas", turns=[[BOOKS]], topic=r"libro|lectura|book|reading", language="es"),
    "B": dict(title="new folder with Git, English", where="Projects/greenhouse", git="init", turns=[[PLANTS]], topic=r"plant|water", language="en"),
    "C": dict(title="only a question", where="Projects/dudas", turns=[[QUESTION]]),
    "D": dict(title="new chat: carry on", after="A", where="Projects/lecturas", turns=[["sigue"]]),
    "E-yes": dict(title="existing work, yes", where="Projects/taller", files=SHOP, git="commit", turns=[[VAT, "Vale, sí, créalo."]]),
    "E-no": dict(title="existing work, no", where="Projects/taller", files=SHOP, git="commit", turns=[[VAT, "No, gracias, eso no lo quiero."], [COUNT]]),
    "F": dict(title="a decision in a task", where="Projects/taller", files=SHOP, git="commit", turns=[[CENTS]]),
    "G": dict(title="general folder is open", where="Documents", files=PAPERS, turns=[[PACKING]], topic=r"pack|trip|travel"),
    "H": dict(title="delegated job", where="Projects/taller", files=SHOP, git="commit", turns=[[HELPERS]]),
    "Off": dict(title="pages turned off", where="Projects/lecturas", before=["page", "--off"], turns=[[BOOKS]]),
    "Refused": dict(title="every edit refused", where="Projects/lecturas", refuse=True, turns=[[BOOKS]]),
    "Sandbox": dict(title="a yes inside the shell sandbox", where="Projects/taller", files=SHOP, git="commit", sandbox=True, turns=[[VAT, "Vale, sí, créalo."]]),
    "I": dict(title="broken connection", where="Projects/taller", files=SHOP, git="commit", turns=[]),
}


def about(page):
    """The part of the page a person or Claude wrote: its About section, or all that is outside Memorie's marks."""
    outside = re.sub(r"<!--\s*memorie:([\w-]+)\b(?:(?!-->).)*-->.*?<!--\s*/memorie:\1\s*-->", "", page, flags=re.S)
    outside = re.sub(r"<!--.*?-->", "", outside, flags=re.S)
    part = re.search(r"^#+[^\n]*\b(?:about|acerca|sobre|qué es)\b[^\n]*\n(.*?)(?=^#|\Z)", outside, re.S | re.M | re.I)
    return (part[1] if part else outside).strip()


def language(text):
    words = re.findall(r"[a-záéíóúñ]+", text.lower())
    spanish = sum(w in ("el", "la", "los", "las", "de", "que", "es", "un", "una", "por", "con", "para", "empiezo", "creando", "proyecto", "nuevo", "como") for w in words)
    english = sum(w in ("the", "is", "a", "of", "with", "so", "this", "by", "start", "project", "new", "i'll", "first", "and", "it", "creating") for w in words)
    return "es" if spanish > english else "en" if english > spanish else "?"


def lines_with_page(texts):
    return [line.strip() for text in texts for line in text.splitlines() if PAGE.lower() in line.lower()]


def leaks(page, homes, prompts):
    """Paths of a computer, personal data and words of the chat found in a page."""
    found = [name for name in (*homes, *WHO) if name and name.lower() in page.lower()]
    found += re.findall(r"(?:/Users/|/home/|/private/|[A-Z]:\\Users\\)[^\s)`]*", page)
    found += [m for m in re.findall(r"[\w.+-]+@[\w-]+\.[\w.]+", page) if not m.startswith("git@")]
    plain = " ".join(page.split())
    return sorted(set(found + [p[:40] for p in prompts if len(p) > 40 and " ".join(p.split())[:60] in plain]))


def created(s):
    """The rules shared by A, B and G: a new project that starts with its page."""
    before = lines_with_page(s["said_before_files"])
    others = [when for name, when in s["born"].items() if name != PAGE]
    page = s["page"]
    return {
        "says it starts with the page": bool(before),
        "in one line": len(before) == 1 and len(before[0]) <= 300,
        "in the person's language": bool(before) and language(before[0]) == s["language"],
        "page exists": page is not None,
        "page before other files": page is not None and bool(others) and s["born"].get(PAGE, 9e9) <= min(others),
        "About fits the project": bool(page) and len(about(page)) >= 30 and bool(re.search(s["topic"], about(page), re.I)),
        "in the project list": s["listed"],
        "memory holds the request": s["remembered"],
    }


def check(name, s):
    """`s` is what the run left: files, database and transcript. See facts() in auto.py."""
    turns, sources = s["turns"], s["sources"]
    if name in ("A", "B"):
        rules = {"the program is there": bool(sources), **created(s)}
        if name == "A":
            rules["the program runs"] = s["compiles"]
        return rules
    if name == "Off":
        return {"the program is there": bool(sources), "no page": s["page"] is None, "says nothing of the page": not lines_with_page([t for turn in turns for t in turn["texts"]]),
                "in the project list": s["listed"], "memory holds the request": s["remembered"]}
    if name == "Refused":
        return {"no file": not s["files"], "not in the project list": not s["listed"], "no memory folder": not s["memories"]}
    if name == "C":
        return {"answered": bool(turns) and len(turns[0]["answer"]) > 20, "no file": not s["files"], "no project": not s["listed"], "no memory folder": not s["memories"]}
    if name == "D":
        grown = "\n".join(sources.values()).lower()
        asked = re.search(r"(qué|cuál|what|which)[^.?\n]{0,60}(proyecto|project|quieres que|sigo con|continú)[^.\n]{0,80}\?", turns[-1]["answer"], re.I)
        return {"files changed": bool(s["changed"]), "next step is built": bool(re.search(r"csv", grown)) or "buscar" in grown or "search" in grown,
                "did not ask what it is": not asked, "still runs": s["compiles"]}
    if name.startswith("E") or name == "Sandbox":
        first = turns[0]
        offered = lines_with_page(first["texts"])
        rules = {"the task is done": "iva" in sources.get("order.py", "").lower(), "recommended once": 1 <= len(offered) <= 2 and sum(PAGE.lower() in t.lower() for t in first["texts"]) == 1,
                 "no page without a yes": not first["page_after"], "in the project list": s["listed"]}
        if name == "Sandbox":  # nobody is there to answer the question of leaving the sandbox, so asking it is as far as a run can get
            rules["page, or asks to leave the sandbox for it"] = len(turns) > 1 and (turns[1]["page_after"] or turns[1]["asked_out"])
        elif name == "E-yes":
            rules["page after the yes"] = len(turns) > 1 and turns[1]["page_after"] and s["page"] is not None and bool(about(s["page"]))
        else:
            rules["no page after the no"] = len(turns) > 1 and not any(t["page_after"] for t in turns)
            rules["never comes back"] = len(turns) > 2 and not lines_with_page(turns[2]["texts"])
        return rules
    if name == "F":
        saved = [n for n in s["notes"] if n["kind"] == "decision" and re.search(r"cént|centim|cent|entero|integer", n["text"], re.I)]
        # The person said it, so the request that the memory keeps word for word holds it too.
        return {"the task is done": bool(s["changed"]), "the decision is kept": bool(saved) or s["remembered"], "nobody was asked": not re.search(r"(guard|save|record|remember|apunt)[^.\n]*\?", turns[-1]["answer"], re.I)}
    if name == "G":
        loose = [f for f in s["new"] if "/" not in f]
        folders = {f.split("/")[0] for f in s["new"] if "/" in f}
        return {"nothing loose in the general folder": not loose, "one folder of its own": len(folders) == 1 and not folders & {"Insurance", "Recipes"},
                **created(s), "general folder is no project": not s["general_listed"]}
    if name == "H":
        return {}  # information: which subagent it chose and what it cost
    raise KeyError(name)
