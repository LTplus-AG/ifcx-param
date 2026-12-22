# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.
"""Tests what validate-ifc.py does with a rule that stops. Needs neither the rules nor IfcOpenShell.

Usage: python validate-ifc-test.py
"""

import importlib.util
import os
import unittest
from types import SimpleNamespace

SPEC = importlib.util.spec_from_file_location('validate_ifc', os.path.join(os.path.dirname(os.path.abspath(__file__)), 'validate-ifc.py'))
validate = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(validate)

FAULT = 'TypeError: Line() takes no arguments'
ROUND, STRAIGHT = ((1, 0), (0.6, 0.8), (0, 1)), ((0, 0), (0.5, 1e-6), (1, 0))


def model(points, segments=(('IfcArcIndex', (1, 2, 3)), ('IfcLineIndex', (3, 1))), precisions=(1e-5,)):
    """A file of one curve in metres, with the precision of our exports unless another is given."""
    parts = [SimpleNamespace(is_a=lambda name, kind=kind: name == kind, wrappedValue=indices) for kind, indices in segments]
    entities = {'IfcGeometricRepresentationContext': [SimpleNamespace(Precision=p) for p in precisions],
                'IfcIndexedPolyCurve': [SimpleNamespace(Points=SimpleNamespace(CoordList=points), Segments=parts, id=lambda: 22)]}
    return SimpleNamespace(by_type=lambda name, subtypes=True: entities[name])


def report(rule, status, message):
    """The report of one rule whose second step ends like this, in the form that behave writes."""
    steps = [{'name': 'Given', 'result': {'status': 'passed'}}, {'name': 'Then', 'result': {'status': status, 'error_message': message}}]
    return [{'name': f'{rule} - a rule', 'elements': [{'name': 'a scenario', 'steps': steps}]}]


def read(rule, status, message, points=ROUND):
    problems, _, arcs = validate.read_report(report(rule, status, message), model(points))
    return problems, arcs


class StoppedRule(unittest.TestCase):
    def test_gem113_at_an_arc_is_checked_here(self):
        self.assertEqual(read('GEM113', 'failed', ['Traceback (most recent call last):', FAULT]), ([], 1))

    def test_gem113_at_a_straight_arc_is_a_problem(self):
        problems, arcs = read('GEM113', 'failed', ['Traceback (most recent call last):', FAULT], STRAIGHT)
        self.assertEqual((len(problems), arcs), (1, 1))
        self.assertIn('arc (1, 2, 3) of #22 is straight', problems[0])

    def test_any_other_stop_stays_a_problem(self):
        for rule, status, message in (
            ('GEM112', 'failed', [FAULT]),
            ('GEM113', 'failed', ['TypeError: distance() takes no arguments']),
            ('GEM113', 'failed', [FAULT, 'ZeroDivisionError']),
            ('GEM113', 'failed', [f'Other{FAULT}']),
            ('GEM113', 'failed', None),
            ('GEM113', 'undefined', [FAULT]),
        ):
            with self.subTest(rule=rule, status=status, message=message):
                self.assertEqual(read(rule, status, message), ([f'{rule}: did not run to its end: a scenario: Then'], None))

    def test_another_rule_that_stops_beside_gem113_stays_a_problem(self):
        both = report('GEM113', 'failed', [FAULT]) + report('GEM112', 'failed', ['ValueError'])
        problems, _, arcs = validate.read_report(both, model(ROUND))
        self.assertEqual((problems, arcs), (['GEM112: did not run to its end: a scenario: Then'], 1))


class Arcs(unittest.TestCase):
    def test_arcs(self):
        away = tuple((x + 5, y + 7, 2) for x, y in STRAIGHT)
        for points, indices, text in (
            (ROUND, (1, 2, 3), None),
            (STRAIGHT, (1, 2, 3), 'is straight'),
            (away, (1, 2, 3), 'is straight'),
            (((0, 0), (0.5, 0.5), (0, 0)), (1, 2, 3), 'ends where it starts'),
            (ROUND, (1, 2, 4), 'does not name three points'),
            (ROUND, (0, 1, 2), 'does not name three points'),
        ):
            with self.subTest(points=points, indices=indices):
                count, problems = validate.check_arcs(model(points, (('IfcArcIndex', indices),)))
                self.assertEqual((count, len(problems)), (1, 0 if text is None else 1))
                self.assertIn(text or '', ''.join(problems))

    def test_every_arc_of_every_curve(self):
        file = model(ROUND + STRAIGHT, (('IfcArcIndex', (1, 2, 3)), ('IfcArcIndex', (4, 5, 6))))
        second = model(STRAIGHT).by_type('IfcIndexedPolyCurve')[0]
        second.id = lambda: 23
        file.by_type('IfcIndexedPolyCurve').append(second)
        count, problems = validate.check_arcs(file)
        self.assertEqual((count, len(problems)), (3, 2))
        self.assertIn('arc (4, 5, 6) of #22 is straight', problems[0])
        self.assertIn('arc (1, 2, 3) of #23 is straight', problems[1])

    def test_largest_precision_of_the_contexts_counts(self):
        for precisions, straight in (((1e-7, 1e-5), 1), ((1e-5, 1e-7), 1), ((1e-7, None), 0), ((), 1)):
            with self.subTest(precisions=precisions):
                self.assertEqual(len(validate.check_arcs(model(STRAIGHT, precisions=precisions))[1]), straight)

    def test_curve_without_segments(self):
        self.assertEqual(validate.check_arcs(model(ROUND, ())), (0, []))


if __name__ == '__main__':
    unittest.main()
