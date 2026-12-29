import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Random;

/** Tables of keys that share slots: the hashes put in, and the places they are read back in. */
class GenHashTable {
    record Key(int hash, int place) {
        @Override public int hashCode() { return hash; }
    }

    static void write(String name, List<Integer> hashes) {
        Map<Key, Integer> table = new HashMap<>();
        for (int i = 0; i < hashes.size(); i++) table.put(new Key(hashes.get(i), i), i);
        StringBuilder line = new StringBuilder(name).append('\t');
        for (int h : hashes) line.append(h).append(' ');
        line.setCharAt(line.length() - 1, '\t');
        for (int place : table.values()) line.append(place).append(' ');
        System.out.println(line.toString().stripTrailing());
    }

    /** `count` different hashes in no more than `slots` slots of a table of `size`. */
    static List<Integer> crowded(Random random, int count, int slots, int size) {
        List<Integer> hashes = new ArrayList<>();
        while (hashes.size() < count) {
            int slot = random.nextInt(slots);
            int hash = slot + size * (random.nextInt(4096) - 2048);
            if (!hashes.contains(hash)) hashes.add(hash);
        }
        return hashes;
    }

    public static void main(String[] args) {
        Random random = new Random(358);
        write("one", List.of(7));
        for (int count : new int[] {8, 9, 10, 12, 13}) write("small-" + count, crowded(random, count, 1, 16));
        for (int count : new int[] {9, 10, 11, 12, 20, 40, 60}) write("one-slot-" + count, crowded(random, count, 1, 1024));
        for (int count : new int[] {50, 100, 200}) write("few-slots-" + count, crowded(random, count, 5, 256));
        for (int count : new int[] {100, 300}) write("divided-" + count, crowded(random, count, 3, 64));
        List<Integer> rising = new ArrayList<>(), falling = new ArrayList<>(), spread = new ArrayList<>();
        for (int i = 0; i < 30; i++) {
            rising.add(i * 4096);
            falling.add((30 - i) * 4096);
        }
        for (int i = 0; i < 200; i++) spread.add(random.nextInt());
        write("rising", rising);
        write("falling", falling);
        write("spread", spread);
    }
}
