import org.obolibrary.robot.*;
import org.semanticweb.owlapi.model.*;
import org.semanticweb.owlapi.formats.*;
import java.io.*;
public class Many {
  public static void main(String[] a) throws Exception {
    PrintStream log = new PrintStream("many.log");
    for (String f : a) {
      File in = new File(f);
      try {
        IOHelper io = new IOHelper();
        OWLOntology o = io.loadOntology(in, false);
        io.saveOntology(o, new FunctionalSyntaxDocumentFormat(), new File(f + ".robot.ofn"), false);
        log.println(f + "\tread");
      } catch (Throwable e) {
        String m = String.valueOf(e.getMessage()).split("\n")[0];
        log.println(f + "\tREFUSED\t" + e.getClass().getSimpleName() + "\t" + m);
      }
    }
  }
}
