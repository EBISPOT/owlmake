import org.apache.jena.query.*; import org.apache.jena.sparql.algebra.*; import java.nio.file.*;
public class Alg { public static void main(String[] a) throws Exception { for(String f:a){ System.out.println("== "+f); System.out.println(Algebra.optimize(Algebra.compile(QueryFactory.create(Files.readString(Paths.get(f)))))); } } }
