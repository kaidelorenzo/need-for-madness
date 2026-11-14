// Original colide followed by original drive, with real RAD wheel geometry.
// The optional damage run includes original body polygons and damage totals.
// Print both phases so a correct shove cannot hide a wrong ground response.
class CarContactEpisodeRunner {
 static void row(int slot,int tick,int phase,Mad[] cars,ContO[] bodies) {
  System.out.printf("%d,%d,%d",slot,tick,phase);
  for(int i=0;i<2;i++) {
   ContO body=bodies[i];Mad car=cars[i];
   for(float value:new float[]{body.x,body.y,body.z,body.xz,body.xy,body.zy,car.speed,car.pxy,car.pzy,car.fxz,car.mxz,car.forca})
    System.out.printf(",%08x",Float.floatToRawIntBits(value));
   for(float[] axis:new float[][]{car.scx,car.scy,car.scz})for(float value:axis)
    System.out.printf(",%08x",Float.floatToRawIntBits(value));
  }
  System.out.printf(",%d,%d%n",cars[0].hitmag,cars[1].hitmag);
 }
 public static void main(String[] args) throws Exception {
  boolean deformation=args.length>1;
  boolean separating=args.length>2;
  int[] slots={0,12,13,14,15};
  String[] names={"2000tornados","audir8","masheen","radicalone","drmonster"};
  for(int scenario=0;scenario<slots.length;scenario++) {
   int slot=slots[scenario];Medium medium=new Medium();xtGraphics xt=new xtGraphics();
   xt.multion=1;xt.lan=true;xt.isbot[0]=true;xt.isbot[1]=true;
   Mad[] cars=new Mad[2];ContO[] bodies=new ContO[2];
   for(int i=0;i<2;i++) {
    ModelRunner model=new ModelRunner();
    java.io.ByteArrayOutputStream text=new java.io.ByteArrayOutputStream();
    try(java.io.PrintStream output=new java.io.PrintStream(text)) {
     model.output=output;
     model.run(args[0]+"/"+(i==0?names[scenario]:"2000tornados")+".rad");
    }
    ContO body=new ContO();body.m=medium;body.keyx=model.keyx;body.keyz=model.keyz;
    body.grat=model.ground;body.maxR=model.maxR;body.x=0;body.y=250-body.grat;
    body.z=i*100;bodies[i]=body;
    if(deformation) {
     java.util.ArrayList<Plane> faces=new java.util.ArrayList<>();
     for(String line:text.toString(java.nio.charset.StandardCharsets.UTF_8).split("\n")) {
      if(!line.startsWith("p,"))continue;
      String[] fields=line.split(",");int count=(fields.length-5)/3;
      int[] x=new int[count],y=new int[count],z=new int[count];
      for(int v=0;v<count;v++) {
       x[v]=Integer.parseInt(fields[5+v*3]);y[v]=Integer.parseInt(fields[6+v*3]);z[v]=Integer.parseInt(fields[7+v*3]);
      }
      faces.add(new Plane(x,y,z));
     }
     body.p=faces.toArray(new Plane[0]);body.npl=body.p.length;
    }
    Mad car=new Mad(new CarDefine(),medium,new Record(),xt,i);car.cn=i==0?slot:0;
    car.speed=(i==0?120:-45)*(separating?-1:1);java.util.Arrays.fill(car.scz,car.speed);
    float distances=0;for(int k=0;k<4;k++)distances+=(float)Math.sqrt(body.keyz[k]*body.keyz[k]+body.keyx[k]*body.keyx[k]);
    car.forca=distances/10000.0f*(float)(car.cd.bounce[car.cn]-0.3);cars[i]=car;
   }
   Trackers track=new Trackers();track.sect=new int[1][1][0];
   for(int tick=0;tick<(deformation?8:21);tick++) {
    cars[0].power=cars[1].power=98;
    cars[0].colide(bodies[0],cars[1],bodies[1]);
    cars[1].colide(bodies[1],cars[0],bodies[0]);
    row(slot,tick,0,cars,bodies);
    for(int i=0;i<2;i++)cars[i].drive(new Control(),bodies[i],track,new CheckPoints());
    row(slot,tick,1,cars,bodies);
   }
  }
 }
}
