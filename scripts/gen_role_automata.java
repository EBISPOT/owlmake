package org.semanticweb.HermiT.structural;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;

import org.semanticweb.owlapi.apibinding.OWLManager;
import org.semanticweb.owlapi.model.IRI;
import org.semanticweb.owlapi.model.OWLDataFactory;
import org.semanticweb.owlapi.model.OWLObjectPropertyExpression;

import rationals.Automaton;
import rationals.State;
import rationals.Transition;

/** The automata HermiT makes of the role boxes of standard input, one to a line. */
class GenRoleAutomata {
    static final OWLDataFactory FACTORY = OWLManager.getOWLDataFactory();

    static OWLObjectPropertyExpression role(String word) {
        boolean inverse = word.startsWith("-");
        OWLObjectPropertyExpression property = FACTORY.getOWLObjectProperty(IRI.create(inverse ? word.substring(1) : word));
        return inverse ? property.getInverseProperty() : property;
    }

    static String word(OWLObjectPropertyExpression role) {
        return (role.isAnonymous() ? "-" : "") + role.getNamedProperty().getIRI();
    }

    static OWLAxioms axioms(String line) {
        OWLAxioms axioms = new OWLAxioms();
        for (String axiom : line.split(";")) {
            String[] words = axiom.split(" ");
            OWLObjectPropertyExpression[] of = new OWLObjectPropertyExpression[words.length - 1];
            for (int i = 0; i < of.length; i++) of[i] = role(words[i + 1]);
            switch (words[0]) {
                case "S":
                    axioms.m_simpleObjectPropertyInclusions.add(of);
                    break;
                case "C":
                    OWLObjectPropertyExpression[] chain = java.util.Arrays.copyOfRange(of, 1, of.length);
                    axioms.m_complexObjectPropertyInclusions.add(new OWLAxioms.ComplexObjectPropertyInclusion(chain, of[0]));
                    break;
                default:
                    axioms.m_explicitInverses.computeIfAbsent(of[0], x -> new HashSet<>()).add(of[1]);
                    axioms.m_explicitInverses.computeIfAbsent(of[1], x -> new HashSet<>()).add(of[0]);
            }
        }
        return axioms;
    }

    static String line(OWLObjectPropertyExpression role, Automaton automaton) {
        Map<Object, Integer> places = new HashMap<>();
        for (Object state : automaton.states()) places.put(state, places.size());
        StringBuilder line = new StringBuilder(word(role)).append('|').append(places.size());
        line.append(' ').append(places.get(automaton.initials().iterator().next()));
        line.append(' ').append(places.get(automaton.terminals().iterator().next()));
        List<String> steps = new ArrayList<>();
        for (Object of : automaton.delta()) {
            Transition step = (Transition) of;
            String by = step.label() == null ? "" : word((OWLObjectPropertyExpression) step.label());
            steps.add("|" + places.get(step.start()) + " " + by + " " + places.get(step.end()));
        }
        steps.sort(null);
        steps.forEach(line::append);
        return line.toString();
    }

    public static void main(String[] args) throws Exception {
        BufferedReader boxes = new BufferedReader(new InputStreamReader(System.in));
        StringBuilder out = new StringBuilder();
        for (String box = boxes.readLine(); box != null; box = boxes.readLine()) {
            Map<OWLObjectPropertyExpression, Automaton> made;
            try {
                made = new ObjectPropertyInclusionManager(axioms(box)).m_automataByProperty;
            } catch (IllegalArgumentException refused) {
                out.append("refused\n");
                continue;
            } catch (StackOverflowError | OutOfMemoryError endless) {
                out.append("endless\n");
                continue;
            }
            List<String> lines = new ArrayList<>();
            made.forEach((role, automaton) -> lines.add(line(role, automaton)));
            lines.sort(null);
            out.append(lines.size()).append('\n');
            lines.forEach(line -> out.append(line).append('\n'));
        }
        System.out.print(out);
    }
}
