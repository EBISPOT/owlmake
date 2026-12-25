// What scripts/gen_hermit_role_automata.sh runs: the automaton HermiT builds for
// each role of each role box on standard input.

import java.lang.reflect.Field;
import java.util.*;
import java.util.stream.Collectors;

import org.semanticweb.HermiT.Configuration;
import org.semanticweb.HermiT.Reasoner;
import org.semanticweb.owlapi.apibinding.OWLManager;
import org.semanticweb.owlapi.io.StringDocumentSource;
import org.semanticweb.owlapi.model.OWLObjectPropertyExpression;
import org.semanticweb.owlapi.model.OWLOntology;

import rationals.Automaton;
import rationals.State;
import rationals.Transition;

public class gen_hermit_role_automata {
    /** The prefixes a role box is written with. */
    static final String[][] PREFIXES = {
        { "obo:", "http://purl.obolibrary.org/obo/" }, { "efo:", "http://www.ebi.ac.uk/efo/" }, { ":", "http://x/" } };

    static Object field(Object of, String name) throws Exception {
        for (Class<?> c = of.getClass(); c != null; c = c.getSuperclass())
            for (Field f : c.getDeclaredFields())
                if (f.getName().equals(name)) {
                    f.setAccessible(true);
                    return f.get(of);
                }
        throw new NoSuchFieldException(name);
    }

    static String shorten(String iri) {
        for (String[] p : PREFIXES)
            if (iri.startsWith(p[1]))
                return p[0] + iri.substring(p[1].length());
        return iri;
    }

    static String name(OWLObjectPropertyExpression role) {
        return (role.isAnonymous() ? "-" : "") + shorten(role.getNamedProperty().getIRI().toString());
    }

    static Set<State> close(Collection<State> states, Map<State, List<Transition>> from) {
        Set<State> closed = new HashSet<>(states);
        Deque<State> pending = new ArrayDeque<>(states);
        while (!pending.isEmpty())
            for (Transition t : from.getOrDefault(pending.pop(), List.of()))
                if (t.label() == null && closed.add(t.end()))
                    pending.add(t.end());
        return closed;
    }

    /** The minimal deterministic automaton of the same words, its states numbered as they are met. */
    static String minimal(Automaton automaton) {
        Map<State, List<Transition>> from = new HashMap<>();
        for (Object t : automaton.delta())
            from.computeIfAbsent(((Transition)t).start(), s -> new ArrayList<>()).add((Transition)t);
        List<Set<State>> subsets = new ArrayList<>(List.of(close(automaton.initials(), from)));
        List<TreeMap<String, Integer>> rows = new ArrayList<>();
        while (rows.size() < subsets.size()) {
            TreeMap<String, Set<State>> reached = new TreeMap<>();
            for (State s : subsets.get(rows.size()))
                for (Transition t : from.getOrDefault(s, List.of()))
                    if (t.label() != null)
                        reached.computeIfAbsent(name((OWLObjectPropertyExpression)t.label()), l -> new HashSet<>()).add(t.end());
            TreeMap<String, Integer> row = new TreeMap<>();
            reached.forEach((label, states) -> {
                Set<State> closed = close(states, from);
                if (!subsets.contains(closed))
                    subsets.add(closed);
                row.put(label, subsets.indexOf(closed));
            });
            rows.add(row);
        }
        int n = rows.size();
        boolean[] ends = new boolean[n];
        for (int i = 0; i < n; i++)
            ends[i] = subsets.get(i).stream().anyMatch(automaton.terminals()::contains);
        int[] group = new int[n];
        for (int i = 0; i < n; i++)
            group[i] = ends[i] ? 1 : 0;
        for (int count = 0;;) {
            Map<String, Integer> signatures = new HashMap<>();
            int[] refined = new int[n];
            for (int i = 0; i < n; i++) {
                int[] g = group;
                String signature = group[i] + rows.get(i).entrySet().stream()
                    .map(e -> " " + e.getKey() + ">" + g[e.getValue()]).collect(Collectors.joining());
                signatures.putIfAbsent(signature, signatures.size());
                refined[i] = signatures.get(signature);
            }
            group = refined;
            if (signatures.size() == count)
                break;
            count = signatures.size();
        }
        List<Integer> met = new ArrayList<>(List.of(group[0]));
        List<Integer> member = new ArrayList<>(List.of(0));
        StringBuilder out = new StringBuilder();
        for (int at = 0; at < member.size(); at++) {
            int state = member.get(at);
            out.append(at).append(ends[state] ? "*:" : ":");
            for (Map.Entry<String, Integer> e : rows.get(state).entrySet()) {
                if (!met.contains(group[e.getValue()])) {
                    met.add(group[e.getValue()]);
                    member.add(e.getValue());
                }
                out.append(' ').append(e.getKey()).append('>').append(met.indexOf(group[e.getValue()]));
            }
            out.append(';');
        }
        return out.toString();
    }

    public static void main(String[] args) throws Exception {
        String prefixes = Arrays.stream(PREFIXES).map(p -> "Prefix(" + p[0] + "=<" + p[1] + ">)\n").collect(Collectors.joining());
        String input = new String(System.in.readAllBytes(), "UTF-8");
        for (String box : input.strip().split("\n\n")) {
            String title = box.lines().findFirst().get();
            String axioms = box.lines().skip(1).collect(Collectors.joining("\n"));
            OWLOntology ontology = OWLManager.createOWLOntologyManager()
                .loadOntologyFromOntologyDocument(new StringDocumentSource(prefixes + "Ontology(\n" + axioms + "\n)\n"));
            System.out.println(title);
            try {
                Reasoner reasoner = new Reasoner(new Configuration(), ontology);
                @SuppressWarnings("unchecked")
                Map<OWLObjectPropertyExpression, Automaton> automata = (Map<OWLObjectPropertyExpression, Automaton>)
                    field(field(reasoner, "m_objectPropertyInclusionManager"), "m_automataByProperty");
                TreeMap<String, String> lines = new TreeMap<>();
                automata.forEach((role, automaton) -> lines.put(name(role), minimal(automaton)));
                lines.forEach((role, automaton) -> System.out.println(role + "\t" + automaton));
            } catch (IllegalArgumentException e) {
                System.out.println(e.getMessage().lines().findFirst().get());
            }
            System.out.println();
        }
    }
}
