import java.io.File;
import java.io.PrintWriter;
import java.lang.reflect.Method;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import org.semanticweb.elk.owlapi.ElkReasoner;
import org.semanticweb.elk.owlapi.ElkReasonerFactory;
import org.semanticweb.elk.reasoner.taxonomy.model.Taxonomy;
import org.semanticweb.elk.reasoner.taxonomy.model.TaxonomyNode;
import org.semanticweb.owlapi.apibinding.OWLManager;
import org.semanticweb.owlapi.model.IRI;
import org.semanticweb.owlapi.model.OWLClass;
import org.semanticweb.owlapi.model.OWLOntology;

/** Args: an ontology, the IRI of a class of it, and a folder: see gen_elk_nodes.sh. */
public class gen_elk_nodes {
  public static void main(String[] args) throws Exception {
    OWLOntology ontology =
        OWLManager.createOWLOntologyManager().loadOntologyFromOntologyDocument(new File(args[0]));
    ElkReasoner reasoner = (ElkReasoner) new ElkReasonerFactory().createReasoner(ontology);
    OWLClass top = ontology.getOWLOntologyManager().getOWLDataFactory().getOWLClass(IRI.create(args[1]));
    PrintWriter below = new PrintWriter(new File(args[2], "below.txt"));
    for (OWLClass c : reasoner.getSubClasses(top, false).getFlattened()) {
      below.println(c.getIRI());
    }
    below.close();
    // The number a node's hash is made of (org.semanticweb.elk.util.hashing.HashGenerator).
    Map<Integer, Integer> numbers = new HashMap<>();
    for (int number = 1; number < 100000; number++) {
      int h = number ^ (number >>> 20) ^ (number >>> 12);
      numbers.put(h ^ (h >>> 7) ^ (h >>> 4), number);
    }
    TreeMap<Integer, String> lines = new TreeMap<>();
    for (Object found : taxonomy(reasoner).getNodes()) {
      TaxonomyNode<?> node = (TaxonomyNode<?>) found;
      StringBuilder line = new StringBuilder(text(node));
      for (Object above : node.equals(taxonomy(reasoner).getBottomNode()) ? List.of() : node.getDirectSuperNodes()) {
        line.append('\t').append(text((TaxonomyNode<?>) above));
      }
      lines.put(numbers.get(node.hashCode()), line.toString());
    }
    PrintWriter nodes = new PrintWriter(new File(args[2], "nodes.txt"));
    lines.forEach((number, line) -> nodes.println(number + "\t" + line));
    nodes.close();
  }

  static String text(TaxonomyNode<?> node) {
    return node.getCanonicalMember().toString().replaceAll("[<>]", "");
  }

  static Taxonomy<?> taxonomy(ElkReasoner reasoner) throws Exception {
    Object internal = reasoner.getInternalReasoner();
    for (Class<?> c = internal.getClass(); c != null; c = c.getSuperclass()) {
      for (Method method : c.getDeclaredMethods()) {
        if (method.getName().equals("getTaxonomyQuietly") && method.getParameterCount() == 0) {
          method.setAccessible(true);
          Object answer = method.invoke(internal);
          if (answer instanceof Taxonomy) {
            return (Taxonomy<?>) answer;
          }
          for (java.lang.reflect.Field field : answer.getClass().getDeclaredFields()) {
            field.setAccessible(true);
            if (field.get(answer) instanceof Taxonomy) {
              return (Taxonomy<?>) field.get(answer);
            }
          }
        }
      }
    }
    throw new IllegalStateException("the reasoner gives no taxonomy");
  }
}
