// Observe the original body follower during the same uneven landing as the
// phase fixture. Mad.drive and sourceStunts are unmodified extracted methods.
class LandingVisualRunner {
 public static void main(String[] args)throws Exception {
  ModelRunner model=new ModelRunner();try(java.io.PrintStream sink=new java.io.PrintStream(java.io.OutputStream.nullOutputStream())){model.output=sink;model.run(args[0]);}
  Mad mad=new Mad(new CarDefine(),new Medium(),new Record(),new xtGraphics(),0);
  ContO body=LandingStepRunner.initialize(mad,model,args);Trackers trackers=LandingMatrixRunner.trackers(0);CheckPoints checkpoints=new CheckPoints();
  System.out.println("tick,roll,pitch,visual_roll,visual_pitch");
  for(int tick=1;tick<=Integer.parseInt(args[3]);tick++) {
   mad.power=98;Control control=LandingStepRunner.controls(0);mad.drive(control,body,trackers,checkpoints);mad.sourceStunts(control,body,checkpoints);
   System.out.println(tick+","+mad.pxy+","+mad.pzy+","+body.xy+","+body.zy);
  }
 }
}
