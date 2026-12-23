within BuildingSimulatorReference;
model RoomAlone "The room without air flow, from one temperature everywhere"
  output Modelica.Units.NonSI.Temperature_degC TOutdoor = Building.outdoorTemperature;

  Room room;
  Buildings.Fluid.Sources.MassFlowSource_T noAir[2](
    redeclare each package Medium = Air,
    each m_flow = 0,
    each X = dryAir,
    each nPorts = 1);
equation
  connect(noAir.ports[1], room.ports);
end RoomAlone;
