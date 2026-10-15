// Executes the unmodified CarDefine.loadstat routine with isolated geometry inputs.
class CustomCarRunner {
 public static void main(String[] args) throws Exception {
  int[][] statistics={{114,150,135,97,104},{16,16,16,16,16},{200,200,200,200,200},
   {88,80,88,200,200},{89,81,191,97,104},{107,119,133,148,192},
   {112,122,128,139,144},{148,150,192,200,16},{192,200,197,16,90}};
  for(int scenario=0;scenario<statistics.length;scenario++) {
   int[] stats=statistics[scenario];int[] physics={72,84,42,100,50,0,74,14,92,86,62,90,64,50,3,4412};
   if(scenario%2==1)physics=new int[]{0,100,0,67,0,100,0,100,0,0,100,80,0,100,0,8000};
   String data="stat("+join(stats)+")\nphysics("+join(physics)+")";
   CarDefine c=new CarDefine();
   c.loadstat(data.getBytes(java.nio.charset.StandardCharsets.UTF_8),"fixture",239,-53,20,16);
   System.out.print(join(stats)+","+join(physics)+",239,-53,20,");
   CarStatsRunner.print(c,16);
  }
 }
 static String join(int[] values) {return java.util.Arrays.stream(values).mapToObj(Integer::toString).collect(java.util.stream.Collectors.joining(","));}
}
