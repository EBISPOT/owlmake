import org.semanticweb.owlapi.apibinding.OWLManager;
import org.semanticweb.owlapi.model.*;
import java.io.File;
import java.util.*;

/** Loads an ontology N times and prints, for each named CURIE, the iteration
 *  order of getAnnotationAssertionAxioms (what OWLAPIOwl2Obo walks), with each
 *  axiom's hashCode and java.util.HashSet bucket. */
public class Probe {
  public static void main(String[] a) throws Exception {
    int loads = Integer.parseInt(a[1]);
    for (int l = 0; l < loads; l++) {
      OWLOntologyManager m = OWLManager.createOWLOntologyManager();
      OWLOntology o = m.loadOntologyFromOntologyDocument(new File(a[0]));
      System.out.println("== load " + l);
      for (int i = 2; i < a.length; i++) {
        IRI iri = IRI.create("http://purl.obolibrary.org/obo/" + a[i].replace(':', '_'));
        Set<OWLAnnotationAssertionAxiom> s = o.getAnnotationAssertionAxioms(iri);
        int n = s.size();
        int cap = 16; while (n > cap * 3 / 4) cap *= 2;
        System.out.println(a[i] + " n=" + n + " cap=" + cap + " " + s.getClass().getSimpleName());
        for (OWLAnnotationAssertionAxiom ax : s) {
          if (!ax.getProperty().getIRI().toString().contains("Synonym")) continue;
          int h = ax.hashCode();
          int spread = h ^ (h >>> 16);
          System.out.println("  bucket=" + (spread & (cap - 1)) + " hash=" + h + " " + ax);
        }
      }
      m.removeOntology(o);
    }
  }
}
