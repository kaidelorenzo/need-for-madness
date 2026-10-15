// Mad.drive excerpt from catb0t/need-for-madness-source, f0874f99c6630085da1d57a51874f68a712a8908.
// Kept in Java as an independent arithmetic oracle. See docs/physics.md for provenance.
public class AccelerationOracle {
    float speed, power;
    int cn = 0;
    CarDefine cd = new CarDefine();
    void accelerate(Control control) {
@@ACCELERATION@@

    }
    public static void main(String[] args) {
        AccelerationOracle oracle = new AccelerationOracle();
        float[] speeds = {-200,-1,0,1,49,50,184,185,281,282,400};
        float[] powers = {0,39,40,75,98};
        for (float speed : speeds) for (float power : powers) for (int bits=0;bits<32;bits++) {
            oracle.speed=speed;oracle.power=power;
            Control c=new Control();c.up=(bits&1)!=0;c.down=(bits&2)!=0;c.handb=(bits&16)!=0;
            oracle.accelerate(c);
            System.out.printf("%08x,%08x,%d,%08x%n",Float.floatToRawIntBits(speed),Float.floatToRawIntBits(power),bits,Float.floatToRawIntBits(oracle.speed));
        }
    }
    static class Control { boolean up,down,handb; }
    static class CarDefine {
        int[] handb={7};
        int[][] swits={{50,185,282}};
        float[][] acelf={{11.0f,5.0f,3.0f}};
    }
}
