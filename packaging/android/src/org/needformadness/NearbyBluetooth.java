package org.needformadness;

import android.bluetooth.*;
import android.bluetooth.le.*;
import android.content.Context;
import android.os.ParcelUuid;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.*;

/** Application-scoped Android 13+ adapter for nfm-nearby's radio owner. */
public final class NearbyBluetooth {
    private static final UUID GAME = uuid(1);
    // Order matches server::ATTRIBUTES (presence, status, open, data).
    private static final List<UUID> ATTRIBUTES = Arrays.asList(uuid(5), uuid(3), uuid(2), uuid(4));
    private static final byte[] OK = {0}, ERROR = {(byte) 255}, YES = {1};
    private final Context context;
    private final BluetoothManager manager;
    private final BluetoothAdapter adapter;
    private final Map<String, Link> links = new HashMap<>();
    private final ArrayDeque<byte[]> scans = new ArrayDeque<>(), requests = new ArrayDeque<>();
    private BluetoothGattServer server;
    private ScanCallback scanner;
    private AdvertiseCallback advertiser;
    private byte[] serviceResult, advertisementResult, advertised;

    private static UUID uuid(int suffix) {
        return UUID.fromString("883291e3-f316-48df-921e-7b67118fead" + suffix);
    }

    public native boolean nativeInstall();

    public NearbyBluetooth(Context context) {
        this.context = context.getApplicationContext();
        manager = this.context.getSystemService(BluetoothManager.class);
        adapter = manager.getAdapter();
    }

    // JNI entry point. Null means pending. Tickets prevent late completion
    // of an operation from being consumed by its replacement.
    public synchronized byte[] exchange(String op, String address, long ticket, byte[] value) {
        switch (op) {
            case "available": return adapter != null && adapter.isEnabled() ? YES : OK;
            case "start": return start();
            case "startScan": startScan(); return OK;
            case "stopScan": stopScan(); return OK;
            case "scan": return scans.poll();
            case "advertise": return advertise(value);
            case "stopAd": stopAd(); return OK;
            case "request": return requests.poll();
            case "reply":
            case "reject":
                server.sendResponse(adapter.getRemoteDevice(address), (int) ticket,
                    op.equals("reply") ? BluetoothGatt.GATT_SUCCESS : BluetoothGatt.GATT_FAILURE, 0, value);
                return OK;
            case "close": close(); return OK;
        }
        Link link = links.get(address);
        if (op.equals("connected")) return link != null && link.ready ? YES : OK;
        if (op.equals("cancel")) {
            if (link != null && link.ticket == ticket) {
                links.remove(address);
                link.close();
            }
            return OK;
        }
        if (op.equals("connect") && (link == null || (link.closed && link.ticket == 0))) {
            links.values().removeIf(l -> l.closed && l.ticket == 0);
            if (links.size() >= 16) return ERROR;
            link = new Link(adapter.getRemoteDevice(address));
            links.put(address, link);
        }
        return link == null ? ERROR : link.execute(op, ticket, value);
    }

    private byte[] start() {
        if (server != null) return serviceResult;
        BluetoothGattService service = new BluetoothGattService(GAME, BluetoothGattService.SERVICE_TYPE_PRIMARY);
        for (int i = 0; i < ATTRIBUTES.size(); i++) {
            service.addCharacteristic(new BluetoothGattCharacteristic(ATTRIBUTES.get(i),
                i < 2 ? BluetoothGattCharacteristic.PROPERTY_READ : BluetoothGattCharacteristic.PROPERTY_WRITE,
                i < 2 ? BluetoothGattCharacteristic.PERMISSION_READ : BluetoothGattCharacteristic.PERMISSION_WRITE_ENCRYPTED));
        }
        Host host = new Host();
        server = manager.openGattServer(context, host);
        host.owner = server;
        if (server == null || !server.addService(service)) return ERROR;
        return null;
    }

    private final class Host extends BluetoothGattServerCallback {
        BluetoothGattServer owner;
        @Override public void onServiceAdded(int status, BluetoothGattService service) {
            synchronized (NearbyBluetooth.this) {
                if (owner == server) serviceResult = status == BluetoothGatt.GATT_SUCCESS ? OK : ERROR;
            }
        }
        @Override public void onCharacteristicReadRequest(BluetoothDevice device, int id, int offset,
                                                           BluetoothGattCharacteristic ch) {
            request(device, id, offset, ch, false, new byte[0]);
        }
        @Override public void onCharacteristicWriteRequest(BluetoothDevice device, int id,
                BluetoothGattCharacteristic ch, boolean prepared, boolean response, int offset, byte[] data) {
            if (response) request(device, id, offset, ch, prepared, data);
        }
        private void request(BluetoothDevice device, int id, int offset, BluetoothGattCharacteristic ch,
                             boolean prepared, byte[] data) {
            synchronized (NearbyBluetooth.this) {
                if (server == null || owner != server) return;
                int index = ATTRIBUTES.indexOf(ch.getUuid());
                if (prepared || offset != 0 || index < 0 || data.length > 512 || requests.size() >= 256) {
                    server.sendResponse(device, id, BluetoothGatt.GATT_FAILURE, offset, null);
                    return;
                }
                requests.add(ByteBuffer.allocate(22 + data.length).putInt(id)
                    .put(device.getAddress().getBytes(StandardCharsets.US_ASCII)).put((byte) index).put(data).array());
            }
        }
    }

    private byte[] advertise(byte[] beacon) {
        if (Arrays.equals(advertised, beacon)) return advertisementResult;
        stopAd();
        BluetoothLeAdvertiser radio = adapter.getBluetoothLeAdvertiser();
        if (radio == null) return ERROR;
        advertised = beacon;
        advertiser = new AdvertiseCallback() {
            @Override public void onStartSuccess(AdvertiseSettings settings) { complete(OK); }
            @Override public void onStartFailure(int code) { complete(ERROR); }
            private void complete(byte[] result) {
                synchronized (NearbyBluetooth.this) {
                    if (advertiser == this) advertisementResult = result;
                }
            }
        };
        radio.startAdvertising(new AdvertiseSettings.Builder().setConnectable(true).build(),
            new AdvertiseData.Builder().addServiceData(new ParcelUuid(GAME), beacon).build(), advertiser);
        return null;
    }

    private void stopAd() {
        BluetoothLeAdvertiser radio = adapter.getBluetoothLeAdvertiser();
        if (advertiser != null && radio != null) radio.stopAdvertising(advertiser);
        advertiser = null;
        advertised = advertisementResult = null;
    }

    private void startScan() {
        scanner = new ScanCallback() {
            @Override public void onScanResult(int type, ScanResult result) {
                ScanRecord record = result.getScanRecord();
                if (record == null || !result.isConnectable()) return;
                ParcelUuid game = new ParcelUuid(GAME);
                byte[] data = record.getServiceData(game);
                String name = record.getDeviceName();
                int kind;
                if (data != null && data.length == 9) kind = 1;
                else if (name != null && name.startsWith("NFMB-")) {
                    kind = 2;
                    data = name.getBytes(StandardCharsets.UTF_8);
                } else if (record.getServiceUuids() != null && record.getServiceUuids().contains(game)) {
                    kind = 0;
                    data = new byte[0];
                } else return;
                synchronized (NearbyBluetooth.this) {
                    if (scanner != this) return;
                    if (scans.size() >= 64) scans.remove();
                    scans.add(ByteBuffer.allocate(18 + data.length)
                        .put(result.getDevice().getAddress().getBytes(StandardCharsets.US_ASCII))
                        .put((byte) kind).put(data).array());
                }
            }
            @Override public void onScanFailed(int error) {
                synchronized (NearbyBluetooth.this) {
                    if (scanner == this) scans.add(new byte[0]);
                }
            }
        };
        adapter.getBluetoothLeScanner().startScan(scanner);
    }

    private void stopScan() {
        BluetoothLeScanner radio = adapter.getBluetoothLeScanner();
        if (scanner != null && radio != null) radio.stopScan(scanner);
        scanner = null;
        scans.clear();
    }

    private void close() {
        stopScan();
        stopAd();
        if (server != null) server.close();
        server = null;
        serviceResult = null;
        requests.clear();
        for (Link link : links.values()) link.close();
        links.clear();
    }

    private final class Link extends BluetoothGattCallback {
        final BluetoothDevice device;
        BluetoothGatt gatt;
        boolean ready, closed;
        long ticket;
        long bondStartDeadline;
        byte[] result;
        Link(BluetoothDevice device) { this.device = device; }

        byte[] execute(String op, long id, byte[] value) {
            if (closed) {
                if (ticket == id) ticket = 0;
                return ERROR;
            }
            if (ticket != 0 && ticket != id) return null;
            boolean first = ticket == 0;
            ticket = id;
            if (op.equals("bond")) {
                int state = device.getBondState();
                if (state == BluetoothDevice.BOND_BONDED) result = OK;
                else if (state == BluetoothDevice.BOND_BONDING) bondStartDeadline = 0;
                else if (first && state == BluetoothDevice.BOND_NONE && device.createBond()) {
                    // createBond can return before the state changes to BOND_BONDING.
                    bondStartDeadline = android.os.SystemClock.elapsedRealtime() + 2000;
                } else if (first || android.os.SystemClock.elapsedRealtime() >= bondStartDeadline) {
                    result = ERROR;
                }
            } else if (first) {
                if (op.equals("connect")) {
                    if (ready) result = OK;
                    else {
                        gatt = device.connectGatt(context, false, this, BluetoothDevice.TRANSPORT_LE);
                        if (gatt == null) close();
                    }
                } else if (!ready) result = ERROR;
                else {
                    BluetoothGattService service = gatt.getService(GAME);
                    if (op.equals("presence")) {
                        if (!gatt.readCharacteristic(service.getCharacteristic(ATTRIBUTES.get(0)))) result = ERROR;
                    } else if (op.equals("open") || op.equals("data")) {
                        BluetoothGattCharacteristic ch = service.getCharacteristic(ATTRIBUTES.get(op.equals("open") ? 2 : 3));
                        if (gatt.writeCharacteristic(ch, value, BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT)
                            != BluetoothStatusCodes.SUCCESS) result = ERROR;
                    } else result = ERROR;
                }
            }
            byte[] answer = result;
            if (answer != null) {
                ticket = 0;
                result = null;
            }
            return answer;
        }

        void close() {
            closed = true;
            ready = false;
            result = ERROR;
            if (gatt != null) gatt.close();
        }
        @Override public void onConnectionStateChange(BluetoothGatt source, int status, int state) {
            synchronized (NearbyBluetooth.this) {
                if (closed) return;
                if (status != BluetoothGatt.GATT_SUCCESS || state == BluetoothProfile.STATE_DISCONNECTED) close();
                else if (state == BluetoothProfile.STATE_CONNECTED && !source.discoverServices()) close();
            }
        }
        @Override public void onServicesDiscovered(BluetoothGatt source, int status) {
            synchronized (NearbyBluetooth.this) {
                if (closed) return;
                BluetoothGattService service = source.getService(GAME);
                if (status != BluetoothGatt.GATT_SUCCESS || service == null) { close(); return; }
                for (UUID id : ATTRIBUTES) {
                    if (service.getCharacteristic(id) == null) { close(); return; }
                }
                ready = true;
                result = OK;
            }
        }
        @Override public void onCharacteristicRead(BluetoothGatt source, BluetoothGattCharacteristic ch,
                                                    byte[] value, int status) {
            synchronized (NearbyBluetooth.this) {
                if (!closed) result = status == BluetoothGatt.GATT_SUCCESS
                    ? ByteBuffer.allocate(1 + value.length).put((byte) 0).put(value).array() : ERROR;
            }
        }
        private byte[] writeStatus(int status) {
            if (status == BluetoothGatt.GATT_SUCCESS) return OK;
            if (status == BluetoothGatt.GATT_INSUFFICIENT_AUTHENTICATION ||
                status == BluetoothGatt.GATT_INSUFFICIENT_ENCRYPTION) return new byte[]{(byte) status};
            return ERROR;
        }
        @Override public void onCharacteristicWrite(BluetoothGatt source, BluetoothGattCharacteristic ch, int status) {
            synchronized (NearbyBluetooth.this) {
                if (!closed) result = writeStatus(status);
            }
        }
    }
}
