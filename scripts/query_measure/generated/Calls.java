import org.apache.jena.query.*; import org.apache.jena.rdf.model.*; import org.apache.jena.graph.*; import java.nio.file.*; import java.util.*;
public class Calls { public static void main(String[] a) throws Exception {
  StringBuilder out=new StringBuilder(); Model m=ModelFactory.createDefaultModel();
  for (String c: Files.readAllLines(Paths.get(a[0]))) { String r;
    try { Query q=QueryFactory.create("PREFIX xsd: <http://www.w3.org/2001/XMLSchema#> SELECT ("+c+" AS ?x) {}");
      try (QueryExecution e=QueryExecutionFactory.create(q,m)) { ResultSet s=e.execSelect(); RDFNode n=s.next().get("x");
        r = n==null ? "" : n.isLiteral() ? "\""+n.asLiteral().getLexicalForm()+"\""+(n.asLiteral().getLanguage().isEmpty()? "^^"+n.asLiteral().getDatatypeURI():"@"+n.asLiteral().getLanguage()) : "<"+n+">"; }
    } catch (Throwable t) { r="FAILS"; }
    out.append(r.replace("\n","\\n").replace("\t","\\t").replace("\r","\\r")).append("\n"); }
  Files.writeString(Paths.get(a[1]), out.toString()); } }
