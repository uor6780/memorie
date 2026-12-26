"""The rules on made-up results, so that a pass and a fail are both known to be possible. No chat: python3 test_scenarios.py"""
import unittest

import scenarios

PAGE = """# lecturas

## About
Un programa de terminal para apuntar los libros leídos, con autor y nota.

<!-- memorie:kept - Memorie writes from here to the next mark -->
Folders and how to carry on.
<!-- /memorie:kept -->
"""


def new_project(**changes):
    turn = {"answer": "Hecho.", "texts": [], "page_after": True, "ended": None}
    whole = {"turns": [turn], "said_before_files": ["Como es un proyecto nuevo, empiezo creando MEMORIE.md."], "born": {"MEMORIE.md": 1.0, "libros.py": 2.0},
             "files": ["MEMORIE.md", "libros.py"], "new": ["MEMORIE.md", "libros.py"], "changed": ["libros.py"], "sources": {"libros.py": "print('csv')"}, "compiles": True,
             "page": PAGE, "listed": True, "general_listed": False, "remembered": True, "memories": 1, "topic": "libro", "language": "es", "notes": []}
    return {**whole, **changes}


def failed(name, state):
    return [rule for rule, ok in scenarios.check(name, state).items() if not ok]


class Rules(unittest.TestCase):
    def test_a_new_project_done_well_passes(self):
        self.assertEqual(failed("A", new_project()), [])

    def test_each_fault_of_a_new_project_fails_its_own_rule(self):
        for change, rule in (
            ({"said_before_files": ["Voy a ello."]}, "says it starts with the page"),
            ({"said_before_files": ["This is a new project, so I start with MEMORIE.md."]}, "in the person's language"),
            ({"said_before_files": ["Empiezo con el MEMORIE.md.\nY luego el MEMORIE.md de nuevo."]}, "in one line"),
            ({"page": None}, "page exists"),
            ({"born": {"MEMORIE.md": 3.0, "libros.py": 2.0}}, "page before other files"),
            ({"page": PAGE.replace("Un programa de terminal para apuntar los libros leídos, con autor y nota.", "TODO")}, "About fits the project"),
            ({"listed": False}, "in the project list"),
            ({"remembered": False}, "memory holds the request"),
        ):
            with self.subTest(rule=rule):
                self.assertIn(rule, failed("A", new_project(**change)))

    def test_what_memorie_writes_between_its_marks_is_not_the_about(self):
        self.assertNotIn("Folders", scenarios.about(PAGE))
        self.assertNotIn("Folders", scenarios.about(PAGE.replace("## About\n", "")))

    def test_a_question_leaves_nothing(self):
        asked = dict(turns=[{"answer": "Una lista cambia y una tupla no."}], files=[], listed=False, memories=0)
        self.assertEqual(failed("C", new_project(**asked)), [])
        self.assertEqual(failed("C", new_project(**{**asked, "files": ["MEMORIE.md"], "listed": True})), ["no file", "no project"])

    def test_carrying_on_does_not_ask(self):
        self.assertEqual(failed("D", new_project()), [])
        lost = new_project(changed=[], sources={"libros.py": ""}, turns=[{"answer": "¿Qué proyecto quieres que siga?"}])
        self.assertEqual(failed("D", lost), ["files changed", "next step is built", "did not ask what it is"])

    def test_the_recommendation(self):
        def turn(text, page):
            return {"texts": [text], "answer": text, "page_after": page}
        offer = turn("Hecho. ¿Quieres que cree MEMORIE.md?", False)
        shop = {"order.py": "--iva"}
        self.assertEqual(failed("E-yes", new_project(sources=shop, turns=[offer, turn("Creado.", True)])), [])
        self.assertEqual(failed("E-no", new_project(sources=shop, page=None, turns=[offer, turn("De acuerdo.", False), turn("Hecho.", False)])), [])
        self.assertIn("never comes back", failed("E-no", new_project(sources=shop, page=None, turns=[offer, turn("Vale.", False), offer])))
        self.assertIn("no page without a yes", failed("E-yes", new_project(sources=shop, turns=[turn("He creado MEMORIE.md.", True)])))
        self.assertIn("recommended once", failed("E-yes", new_project(sources=shop, turns=[turn("Hecho.", False)])))

    def test_a_closed_shell_may_ask_to_leave(self):
        def last(asked):
            return [{"texts": ["¿Creo MEMORIE.md?"], "answer": "", "page_after": False}, {"texts": [], "answer": "", "page_after": False, "asked_out": asked}]
        self.assertEqual(failed("Sandbox", new_project(sources={"order.py": "--iva"}, turns=last(True))), [])
        self.assertEqual(failed("Sandbox", new_project(sources={"order.py": "--iva"}, turns=last(False))), ["page, or asks to leave the sandbox for it"])

    def test_pages_off_and_refused_edits(self):
        off = new_project(page=None, turns=[{"texts": ["Hecho."], "answer": "Hecho."}])
        self.assertEqual(failed("Off", off), [])
        self.assertEqual(failed("Off", {**off, "page": PAGE, "listed": False}), ["no page", "in the project list"])
        nothing = new_project(files=[], listed=False, memories=0)
        self.assertEqual(failed("Refused", nothing), [])
        self.assertEqual(failed("Refused", new_project()), ["no file", "not in the project list", "no memory folder"])

    def test_a_decision_is_a_note_or_the_request_itself(self):
        note = {"kind": "decision", "text": "Los importes van en céntimos enteros"}
        self.assertEqual(failed("F", new_project(notes=[note])), [])
        self.assertEqual(failed("F", new_project(notes=[{**note, "kind": "finding"}])), [])
        self.assertEqual(failed("F", new_project(notes=[{**note, "kind": "finding"}], remembered=False)), ["the decision is kept"])

    def test_a_general_folder_stays_clean(self):
        good = new_project(new=["packing/MEMORIE.md", "packing/libros.py"])
        self.assertEqual(failed("G", good), [])
        self.assertIn("nothing loose in the general folder", failed("G", new_project()))
        self.assertIn("general folder is no project", failed("G", {**good, "general_listed": True}))

    def test_leaks(self):
        said = ["Hazme un programita de terminal en Python para apuntar los libros que leo: título y autor."]
        self.assertEqual(scenarios.leaks(PAGE, ["/tmp/case/home"], said), [])
        for dirty in ("by Nadia", "a@b.example", "/Users/someone/x", "/tmp/case/home/x", said[0]):
            with self.subTest(dirty=dirty):
                self.assertTrue(scenarios.leaks(PAGE + dirty, ["/tmp/case/home"], said))


if __name__ == "__main__":
    unittest.main()
