within BuildingSimulatorReference;
model ColdWaterTank "The cold water tank between a chiller and what it cools: Buildings.Fluid.Storage.Stratified"
  parameter Modelica.Units.NonSI.Temperature_degC TStart = 20;
  parameter Real isStanding = 0 "1 when no water passes it at all";

  output Modelica.Units.NonSI.Temperature_degC TRoom = around "Around the tank";
  output Modelica.Units.NonSI.Temperature_degC TFromChiller = cold;
  output Modelica.Units.NonSI.Temperature_degC TFromLoad = warm;
  output Modelica.Units.SI.MassFlowRate chillerFlow = (1 - isStanding)*chiller.y*m_nominal;
  output Modelica.Units.SI.MassFlowRate loadFlow = (1 - isStanding)*load.y*m_nominal;
  output Modelica.Units.NonSI.Temperature_degC TTop = tank.vol[1].T - 273.15;
  output Modelica.Units.NonSI.Temperature_degC TBottom = tank.vol[segments].T - 273.15;
  output Modelica.Units.NonSI.Temperature_degC TMean = sum(tank.vol.T)/segments - 273.15;

protected
  constant Real around(unit = "degC") = 25;
  constant Real cold(unit = "degC") = 14.5;
  constant Real warm(unit = "degC") = 17.5;
  constant Integer segments = 10
    "As in the engine. How sharp the line between warm and cold water is depends on this number, and no number is right";
  constant Real pi = Modelica.Constants.pi;
  parameter Modelica.Units.SI.MassFlowRate m_nominal = CoolingEquipment.tankWaterFlow/1000*Water.d_const;
  parameter Modelica.Units.SI.Volume V = CoolingEquipment.tankVolume/1000;
  parameter Modelica.Units.SI.Length h = CoolingEquipment.tankHeight;
  parameter Modelica.Units.SI.Length r = sqrt(V/h/pi);
  parameter Modelica.Units.SI.Length insulation = 0.05;
  // So that sides, top and bottom together lose what the equipment file says.
  parameter Modelica.Units.SI.ThermalConductivity k =
    CoolingEquipment.tankHeatLoss/(2*pi*h/log((r + insulation)/r) + 2*pi*r^2/insulation);

  Modelica.Blocks.Sources.TimeTable chiller(
    table = [0, 0; 900, 0; 930, 1; 3600, 1; 3630, 0; 200000, 0]);
  Modelica.Blocks.Sources.TimeTable load(
    table = [0, 0; 1800, 0; 1830, 0.5; 2700, 0.5; 2730, 1; 3600, 1; 3630, 0.5; 5400, 0.5; 5430, 0; 200000, 0]);

  Buildings.Fluid.Storage.Stratified tank(
    redeclare package Medium = Water,
    m_flow_nominal = m_nominal,
    VTan = V,
    hTan = h,
    dIns = insulation,
    kIns = k,
    nSeg = segments,
    T_start = TStart + 273.15);
  Buildings.Fluid.Sources.MassFlowSource_T fromChiller(
    redeclare package Medium = Water, use_m_flow_in = true, T = cold + 273.15, nPorts = 1);
  Buildings.Fluid.Sources.MassFlowSource_T toChiller(
    redeclare package Medium = Water, use_m_flow_in = true, nPorts = 1);
  Buildings.Fluid.Sources.MassFlowSource_T fromLoad(
    redeclare package Medium = Water, use_m_flow_in = true, T = warm + 273.15, nPorts = 1);
  Buildings.Fluid.Sources.Boundary_pT toLoad(redeclare package Medium = Water, nPorts = 1);
  Modelica.Thermal.HeatTransfer.Sources.FixedTemperature room[3](each T = around + 273.15);

equation
  fromChiller.m_flow_in = chillerFlow;
  toChiller.m_flow_in = -chillerFlow;
  fromLoad.m_flow_in = loadFlow;
  connect(fromChiller.ports[1], tank.fluPorVol[segments]);
  connect(toChiller.ports[1], tank.fluPorVol[1]);
  connect(fromLoad.ports[1], tank.port_a);
  connect(tank.port_b, toLoad.ports[1]);
  connect(room[1].port, tank.heaPorSid);
  connect(room[2].port, tank.heaPorTop);
  connect(room[3].port, tank.heaPorBot);
end ColdWaterTank;
