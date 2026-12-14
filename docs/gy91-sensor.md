# GY-91 sensor observation

Keep the ESC battery disconnected. Wire 3V3 → 3V3, GND → GND,
SDA → GPIO21, SCL → GPIO22 and SDO/SA0 → GND. Leave VIN unconnected.
NCS and CSB should connect to 3V3. If left open, a module may communicate
using onboard pull-ups, but a missing response is inconclusive.

Build with `cargo xtask firmware-build`, then explicitly install firmware
through Setup. In Controller → Advanced diagnostics → GY-91 sensor · live motion,
confirm battery disconnection and select **Start readings**.
The controller must be Disarmed with signal OFF. Move or tilt the sensor by
hand: the X/Y/Z acceleration and rotation-rate graphs and numbers should change.
The separate **Check sensor** action reads chip IDs without configuring sensors.

Live observation identifies MPU9250 WHO_AM_I (register 0x75, expected 0x71) at
0x68/0x69 and BMP280 ID (0xD0, expected 0x58) at 0x76/0x77. Usually one address
per chip responds. Unexpected IDs are displayed without treating a different
chip as a verified MPU9250/BMP280. Missing BMP280 does not block MPU9250 data.

Only an identified MPU9250 is configured for observation: wake with PLL clock,
enable axes, select ±2 g and ±250 °/s, enable digital filtering, wait for startup,
then check data-ready and read a coherent 14-byte burst from 0x3B. Sampling is
approximately 10 Hz; sensor UI updates approximately 2.5 Hz. Acceleration uses
16384 LSB/g, angular velocity 131 LSB/(°/s), die temperature raw/333.87 + 21 °C.
These are uncalibrated sensor-axis readings; gravity is included. At rest the
acceleration magnitude should be about 1 g and rotation rate near zero. Die
temperature is not ambient temperature. No attitude, speed or position is inferred.
Compass, pressure and altitude readings are not implemented in this version.

The additive `gy91_probe` and `gy91_listen { enabled }` operations require feature
`gy91-probe-gpio21-22-v1`; old firmware remains usable for ordinary control.
Each loop performs at most one transaction, bounded to 10 ms (rounded to RTOS ticks), after serial
processing. Startup delays do not block STOP. Observation stops on request,
STOP/disarm/handshake, loss of the safe state, I²C errors, or loss of connection (no accepted heartbeat for 1.5 seconds). There is no duration limit; use **Stop readings** to end
observation. The UI requests stop on hide/leave. Stale readings are labelled
historical; stopped data is not shown as live. Sensor failure never faults or
commands the ESC. Results are connection-local and never saved as arming evidence.
Simulation does not fabricate measurements. Tests never access real devices.

References: [MPU9250 register map](https://invensense.tdk.com/wp-content/uploads/2015/02/MPU-9250-Register-Map.pdf),
[MPU9250 product specification](https://mm.digikey.com/Volume0/opasdata/d220001/medias/docus/523/MPU-9250_Rev_1.1.pdf),
[BMP280 datasheet](https://www.bosch-sensortec.com/media/boschsensortec/downloads/datasheets/bst-bmp280-ds001.pdf),
[ESP-IDF 5.3.3 I²C](https://docs.espressif.com/projects/esp-idf/en/v5.3.3/esp32/api-reference/peripherals/i2c.html).
